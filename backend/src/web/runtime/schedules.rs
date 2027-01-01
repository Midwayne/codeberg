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
    background_public_status, is_valid_id, occurrence_request_id, ScheduleInput, ScheduleOwner,
    ScheduleStatus, ScheduledRun,
};
use serde_json::{json, Value};
use std::sync::Arc;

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
            let meta = ctx.store.meta(&job.chat_id).await.ok().flatten();
            let title = meta
                .as_ref()
                .map(|m| m.title.as_str())
                .unwrap_or("Deleted chat");

            summaries.push(json!({
                "id": job.id,
                "kind": "background",
                "chatId": job.chat_id,
                "chatTitle": title,
                "chatDeleted": meta.is_none(),
                "prompt": job.tool,
                "status": background_public_status(job.status),
                "createdAt": job.created_at,
                "finishedAt": job.finished_at,
                "error": job.error,
            }));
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
            Ok((cancelled, stopping)) => json_ok(json!({
                "id": cancelled.id,
                "stopping": stopping,
            })),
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
                Ok(job) => json_ok(json!({
                    "id": job.id,
                    "stopping": job.status.is_unfinished(),
                })),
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
        Ok(Some(job)) => json_ok(job.progress.unwrap_or(Value::Null)),
        Ok(None) => text(
            StatusCode::NOT_FOUND,
            "Background subagent run not found in this project.",
        ),
        Err(err) => map_schedule_error(err),
    }
}

async fn summarize_schedule(ctx: &Arc<ProjectContext>, job: &ScheduledRun) -> Value {
    let meta = ctx.store.meta(&job.chat_id).await.ok().flatten();
    let title = meta
        .as_ref()
        .map(|m| m.title.as_str())
        .unwrap_or("Deleted chat");

    let active_run = if matches!(
        job.status,
        ScheduleStatus::Running | ScheduleStatus::Cancelled
    ) {
        let req_id = occurrence_request_id(job);
        ctx.runs
            .active_request(&job.chat_id, &req_id)
            .and_then(|run| {
                (!run.is_settled()).then(|| {
                    json!({
                        "id": run.id(),
                        "stopping": run.abort_reason().is_some(),
                    })
                })
            })
    } else {
        None
    };

    let model = job
        .selection
        .as_ref()
        .and_then(|sel| sel.get("model"))
        .and_then(Value::as_str);

    let mut summary = json!({
        "id": job.id,
        "chatId": job.chat_id,
        "chatTitle": title,
        "chatDeleted": meta.is_none(),
        "prompt": job.prompt,
        "status": job.status,
        "dueAt": job.due_at,
        "everySeconds": job.every_seconds,
        "afterToolCallId": job.after_tool_call_id,
        "backgroundJobIds": job.background_job_ids,
        "model": model,
        "createdAt": job.created_at,
        "lastRunId": job.last_run_id,
        "error": job.error,
    });

    if let Some(active) = active_run {
        summary["activeRun"] = active;
    }

    summary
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
