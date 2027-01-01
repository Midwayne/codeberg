//! Standalone `/api/schedules` CRUD, cancellation, and background job visibility handlers.
use super::http_util::{
    json_ok, json_status, map_schedule_error, query_params, read_json_body, require_json_mutation,
    require_same_origin, DEFAULT_BODY_LIMIT,
};
use super::hub::ProjectContext;
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::schedules::{
    background_public_status, is_valid_id, occurrence_request_id, BackgroundJob,
    BackgroundJobStatus, BackgroundJobSummary, ScheduleInput, ScheduleOwner, ScheduleStatus,
    ScheduledRun,
};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActiveRunSummary {
    id: String,
    stopping: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleSummaryRow {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background_status: Option<BackgroundJobStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background_job_ids: Option<Vec<String>>,
    chat_id: String,
    chat_title: String,
    chat_deleted: bool,
    prompt: String,
    status: ScheduleStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    due_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    every_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    after_tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    active_run: Option<ActiveRunSummary>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CancelScheduleResponse {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'static str>,
    stopping: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SubagentProgressResponse {
    id: String,
    status: BackgroundJobStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    results: Vec<Value>,
}

pub(crate) async fn handle_schedules(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    let path = request.uri().path().to_owned();

    if path == "/api/schedules" {
        return match *request.method() {
            Method::GET => list_schedules(ctx).await,
            Method::POST => create_schedule(ctx, request).await,
            _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
        };
    }

    let Some(rest) = path.strip_prefix("/api/schedules/") else {
        return text(StatusCode::NOT_FOUND, "not found");
    };

    if let Some(id) = rest.strip_suffix("/subagents") {
        if !is_valid_id(id) {
            return text(StatusCode::NOT_FOUND, "not found");
        }

        return get_subagent_progress(ctx, request, id).await;
    }

    if let Some(id) = rest.strip_suffix("/cancel") {
        if !is_valid_id(id) {
            return text(StatusCode::NOT_FOUND, "not found");
        }
        if let Err(response) =
            require_json_mutation(&request, Method::POST, "schedule cancellations")
        {
            return response;
        }

        return cancel_schedule(ctx, id).await;
    }

    if !rest.contains('/') && is_valid_id(rest) {
        if *request.method() != Method::DELETE {
            return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        }
        if let Err(response) = require_same_origin(request.headers(), "schedule cancellations") {
            return response;
        }

        return cancel_schedule(ctx, rest).await;
    }

    text(StatusCode::NOT_FOUND, "not found")
}

async fn list_schedules(ctx: &Arc<ProjectContext>) -> Response {
    let jobs = match ctx.scheduler.list_all().await {
        Ok(items) => items,
        Err(err) => return map_schedule_error(err),
    };

    let mut summaries = Vec::with_capacity(jobs.len());
    for job in jobs {
        summaries.push(summarize_schedule(ctx, &job).await);
    }

    if let Ok(bg_jobs) = ctx.scheduler.background().list_all().await {
        for job in bg_jobs {
            summaries.push(summarize_background_job(ctx, job).await);
        }
    }

    json_ok(summaries)
}

async fn create_schedule(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "schedule changes") {
        return response;
    }

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let chat_id = body
        .get("chatId")
        .or_else(|| body.get("chat_id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let source_run_id = body
        .get("sourceRunId")
        .or_else(|| body.get("source_run_id"))
        .and_then(Value::as_str)
        .unwrap_or("manual")
        .to_owned();

    let owner = ScheduleOwner {
        chat_id,
        source_run_id,
        selection: body.get("selection").cloned().filter(|v| !v.is_null()),
    };

    let input = ScheduleInput {
        prompt: body
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        run_at: string_field(&body, "run_at", "runAt"),
        delay_seconds: float_field(&body, "delay_seconds", "delaySeconds"),
        every_seconds: float_field(&body, "every_seconds", "everySeconds"),
        after_tool_call_id: string_field(&body, "after_tool_call_id", "afterToolCallId"),
        background_job_ids: string_list_field(&body, "background_job_ids", "backgroundJobIds"),
    };

    match ctx.scheduler.create_now(owner, input).await {
        Ok(created) => {
            ctx.scheduler.start().await;
            json_status(StatusCode::CREATED, created)
        }
        Err(err) => map_schedule_error(err),
    }
}

async fn cancel_schedule(ctx: &Arc<ProjectContext>, id: &str) -> Response {
    let jobs = match ctx.scheduler.list_all().await {
        Ok(items) => items,
        Err(err) => return map_schedule_error(err),
    };

    if let Some(job) = jobs.into_iter().find(|item| item.id == id) {
        return match ctx.scheduler.cancel_and_abort(&job.chat_id, &job.id).await {
            Ok((cancelled, stopping)) => json_ok(CancelScheduleResponse {
                id: cancelled.id,
                kind: None,
                stopping,
            }),
            Err(err) => map_schedule_error(err),
        };
    }

    if let Ok(bg_jobs) = ctx.scheduler.background().list_all().await {
        if let Some(found) = bg_jobs.into_iter().find(|item| item.id == id) {
            return match ctx
                .scheduler
                .background()
                .cancel(&found.chat_id, &found.id)
                .await
            {
                Ok(job) => json_ok(CancelScheduleResponse {
                    id: job.id,
                    kind: Some("background"),
                    stopping: job.status == BackgroundJobStatus::Cancelling,
                }),
                Err(err) => map_schedule_error(err),
            };
        }
    }

    text(
        StatusCode::NOT_FOUND,
        "Scheduled run not found in this project.",
    )
}

async fn get_subagent_progress(ctx: &Arc<ProjectContext>, request: Request, id: &str) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let params = query_params(request.uri());
    let Some(chat_id) = params.get("chat").filter(|value| !value.is_empty()) else {
        return text(StatusCode::BAD_REQUEST, "chat is required");
    };

    match ctx.scheduler.background().get_optional(chat_id, id).await {
        Ok(Some(job)) => {
            let results = extract_subagent_results(&job);
            json_ok(SubagentProgressResponse {
                id: job.id,
                status: job.status,
                error: job.error,
                results,
            })
        }
        Ok(None) => text(
            StatusCode::NOT_FOUND,
            "Background subagent run not found in this project.",
        ),
        Err(err) => map_schedule_error(err),
    }
}

async fn chat_meta_summary(ctx: &Arc<ProjectContext>, chat_id: &str) -> (String, bool) {
    let meta = ctx.store.meta(chat_id).await.ok().flatten();
    let title = meta
        .as_ref()
        .map(|item| item.title.clone())
        .unwrap_or_else(|| "Deleted chat".to_owned());

    (title, meta.is_none())
}

async fn summarize_schedule(ctx: &Arc<ProjectContext>, job: &ScheduledRun) -> ScheduleSummaryRow {
    let (chat_title, chat_deleted) = chat_meta_summary(ctx, &job.chat_id).await;

    let active_run = if matches!(
        job.status,
        ScheduleStatus::Running | ScheduleStatus::Cancelled
    ) {
        let req_id = occurrence_request_id(job);
        ctx.runs
            .active_request(&job.chat_id, &req_id)
            .and_then(|run| {
                (!run.is_settled()).then(|| ActiveRunSummary {
                    id: run.id().to_owned(),
                    stopping: run.abort_reason().is_some(),
                })
            })
    } else {
        None
    };

    let model = job
        .selection
        .as_ref()
        .and_then(|sel| sel.get("model"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    ScheduleSummaryRow {
        id: job.id.clone(),
        kind: None,
        background_status: None,
        background_job_ids: job.background_job_ids.clone(),
        chat_id: job.chat_id.clone(),
        chat_title,
        chat_deleted,
        prompt: job.prompt.clone(),
        status: job.status,
        due_at: job.due_at,
        every_seconds: job.every_seconds,
        after_tool_call_id: job.after_tool_call_id.clone(),
        model,
        created_at: job.created_at,
        last_run_id: job.last_run_id.clone(),
        error: job.error.clone(),
        active_run,
    }
}

async fn summarize_background_job(
    ctx: &Arc<ProjectContext>,
    job: BackgroundJobSummary,
) -> ScheduleSummaryRow {
    let (chat_title, chat_deleted) = chat_meta_summary(ctx, &job.chat_id).await;

    ScheduleSummaryRow {
        id: job.id,
        kind: Some("background"),
        background_status: Some(job.status),
        background_job_ids: None,
        chat_id: job.chat_id,
        chat_title,
        chat_deleted,
        prompt: job.tool,
        status: background_public_status(job.status),
        due_at: None,
        every_seconds: None,
        after_tool_call_id: None,
        model: None,
        created_at: job.created_at,
        last_run_id: Some(job.source_run_id),
        error: job.error,
        active_run: None,
    }
}

fn extract_subagent_results(job: &BackgroundJob) -> Vec<Value> {
    let from_value = |source: Option<&Value>| {
        source
            .and_then(|value| value.get("results"))
            .and_then(Value::as_array)
            .cloned()
    };

    from_value(job.output.as_ref())
        .or_else(|| from_value(job.progress.as_ref()))
        .unwrap_or_default()
}

fn string_field(body: &Value, snake: &str, camel: &str) -> Option<String> {
    body.get(snake)
        .or_else(|| body.get(camel))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn float_field(body: &Value, snake: &str, camel: &str) -> Option<f64> {
    body.get(snake)
        .or_else(|| body.get(camel))
        .and_then(Value::as_f64)
}

fn string_list_field(body: &Value, snake: &str, camel: &str) -> Option<Vec<String>> {
    body.get(snake)
        .or_else(|| body.get(camel))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
}
