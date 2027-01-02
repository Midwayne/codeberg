//! Handlers for dreaming, codebase study, knowledge findings, and portable memory routes.

use super::http_util::{json_ok, json_status, read_json_body, DEFAULT_BODY_LIMIT};
use super::hub::ProjectContext;
use super::learning::{
    blocking_json, knowledge_unavailable, map_learning_error, require_learning_write,
    wake_learning_worker,
};
use crate::web::text;
use axum::extract::Request;
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use codeberg_d::local_views::learning::{
    read_codebase_study_status, read_knowledge_findings_with_repos,
};
use codeberg_learning::knowledge::{capture_repositories, DreamingStatus};
use codeberg_learning::learning::{EnqueueOptions, JobKind};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use time::OffsetDateTime;

pub(super) async fn handle_dreaming(
    ctx: &Arc<ProjectContext>,
    request: Request,
    path: &str,
) -> Response {
    if path == "/api/learning/dreaming" {
        return match *request.method() {
            Method::GET => get_dreaming_dashboard(ctx).await,
            Method::POST => post_dreaming_request(ctx, request).await,
            _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
        };
    }

    let id = path
        .strip_prefix("/api/learning/dreaming/")
        .unwrap_or_default()
        .to_owned();

    if !is_valid_dreaming_id(&id) {
        return text(StatusCode::BAD_REQUEST, "invalid dreaming report id");
    }

    match *request.method() {
        Method::GET => get_dreaming_report(ctx, &id).await,
        Method::POST => post_dreaming_decision(ctx, request, &id).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

async fn get_dreaming_dashboard(ctx: &Arc<ProjectContext>) -> Response {
    let settings = match ctx.learning.settings() {
        Ok(settings) => settings,
        Err(err) => return map_learning_error(err),
    };
    let repos = capture_repositories(&ctx.project_roots).await;

    match ctx
        .knowledge
        .dreaming()
        .dashboard(ctx.knowledge.store(), &repos, &settings)
        .await
    {
        Ok(mut dash) => {
            if let Some(obj) = dash.as_object_mut() {
                let can_generate =
                    settings.enabled && settings.knowledge && ctx.knowledge.has_learning_model();
                obj.insert("canGenerate".to_owned(), Value::Bool(can_generate));
            }
            json_ok(dash)
        }
        Err(err) => map_learning_error(err),
    }
}

async fn get_dreaming_report(ctx: &Arc<ProjectContext>, id: &str) -> Response {
    let mut report = match ctx.knowledge.dreaming().get(id) {
        Ok(Some(report)) => report,
        Ok(None) => return text(StatusCode::NOT_FOUND, "dreaming report not found"),
        Err(err) => return map_learning_error(err),
    };

    if report.status == DreamingStatus::Applied {
        let repos = capture_repositories(&ctx.project_roots).await;
        let in_effect = ctx
            .knowledge
            .dreaming()
            .in_effect(ctx.knowledge.store(), &repos)
            .await
            .unwrap_or_default();
        report.in_effect = Some(in_effect.contains(&report.id));
    }

    json_ok(report)
}

pub(super) async fn handle_codebase(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    match *request.method() {
        Method::GET => {
            if let Some(controller) = ctx.learning.knowledge_controller() {
                return match controller.codebase_status().await {
                    Ok(value) => json_ok(value),
                    Err(err) => map_learning_error(err),
                };
            }

            let root = ctx.learning_dir.clone();
            let available = ctx.knowledge.has_learning_model();
            blocking_json(move || read_codebase_study_status(&root, available)).await
        }
        Method::POST => {
            if let Err(resp) = require_learning_write(&request, "study requests", false) {
                return resp;
            }

            match ctx.learning.settings() {
                Ok(settings) if settings.enabled && settings.codebase_learnings => {}
                Ok(_) => {
                    return text(
                        StatusCode::CONFLICT,
                        "Codebase study is paused. Enable it in Settings.",
                    );
                }
                Err(err) => return map_learning_error(err),
            }

            let Some(controller) = ctx.learning.knowledge_controller() else {
                return knowledge_unavailable();
            };

            match controller.trigger_codebase_study().await {
                Ok(value) => json_status(StatusCode::ACCEPTED, value),
                Err(err) => map_learning_error(err),
            }
        }
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

pub(super) async fn handle_knowledge(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let root = ctx.learning_dir.clone();
    let repos = capture_repositories(&ctx.project_roots).await;

    blocking_json(move || {
        let findings = read_knowledge_findings_with_repos(&root, Some(&repos))?;
        Ok(serde_json::to_value(findings).unwrap_or(Value::Null))
    })
    .await
}

pub(super) async fn handle_portable(
    ctx: &Arc<ProjectContext>,
    request: Request,
    path: &str,
    params: &HashMap<String, String>,
) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    match ctx.learning.settings() {
        Ok(settings) if settings.enabled && settings.portable => {}
        Ok(_) => {
            return text(
                StatusCode::CONFLICT,
                "Portable memory is off. Turn on Share memory with other agents in Settings → Learning.",
            );
        }
        Err(err) => return map_learning_error(err),
    }

    let raw_format = params
        .get("format")
        .map(String::as_str)
        .unwrap_or("markdown");
    let format = match raw_format {
        "" | "markdown" | "md" => "markdown",
        "json" => "json",
        _ => return text(StatusCode::BAD_REQUEST, "format must be markdown or json"),
    };

    let Some(controller) = ctx.learning.knowledge_controller() else {
        return knowledge_unavailable();
    };

    if path.ends_with("/status") {
        return match controller.portable_status().await {
            Ok(status) => json_ok(status),
            Err(err) => map_learning_error(err),
        };
    }

    match controller.export_portable(format).await {
        Ok(pack) => {
            let day = OffsetDateTime::now_utc().date().to_string();
            let disposition = format!(
                "attachment; filename=\"codeberg-memory-{day}.{}\"",
                pack.extension
            );

            (
                StatusCode::OK,
                [
                    (header::CACHE_CONTROL, "no-store".to_owned()),
                    (header::CONTENT_TYPE, pack.content_type.to_owned()),
                    (header::CONTENT_DISPOSITION, disposition),
                ],
                pack.body,
            )
                .into_response()
        }
        Err(err) => map_learning_error(err),
    }
}

async fn post_dreaming_request(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if let Err(resp) = require_learning_write(&request, "knowledge changes", true) {
        return resp;
    }

    match ctx.learning.settings() {
        Ok(settings) if settings.enabled && settings.knowledge => {}
        Ok(_) => {
            return text(
                StatusCode::CONFLICT,
                "Knowledge is paused. Enable it in Settings.",
            );
        }
        Err(err) => return map_learning_error(err),
    }

    let Some(controller) = ctx.learning.knowledge_controller() else {
        return knowledge_unavailable();
    };

    match controller.request_dreaming().await {
        Ok(value) => {
            wake_learning_worker(ctx);
            json_status(StatusCode::ACCEPTED, value)
        }
        Err(err) => map_learning_error(err),
    }
}

async fn post_dreaming_decision(ctx: &Arc<ProjectContext>, request: Request, id: &str) -> Response {
    if let Err(resp) = require_learning_write(&request, "knowledge changes", true) {
        return resp;
    }

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(val) => val,
        Err(resp) => return resp,
    };

    let Some(action) = body
        .get("action")
        .and_then(Value::as_str)
        .filter(|a| matches!(*a, "apply" | "undo" | "dismiss"))
    else {
        return text(StatusCode::BAD_REQUEST, "invalid dreaming action");
    };

    let Some(controller) = ctx.learning.knowledge_controller() else {
        return knowledge_unavailable();
    };

    match controller.decide_dreaming(id, action).await {
        Ok(value) => {
            if matches!(action, "apply" | "undo") {
                enqueue_portable_sync_if_enabled(ctx);
            }

            json_ok(value)
        }
        Err(err) => map_learning_error(err),
    }
}

fn enqueue_portable_sync_if_enabled(ctx: &ProjectContext) {
    let portable_enabled = ctx
        .learning
        .settings()
        .ok()
        .is_some_and(|settings| settings.enabled && settings.portable);

    if !portable_enabled {
        return;
    }

    let opts = EnqueueOptions {
        requeue_completed: true,
        source_refresh: false,
    };

    if ctx
        .learning
        .queue
        .enqueue(JobKind::SyncPortable, "portable-sync", opts)
        .is_ok()
    {
        wake_learning_worker(ctx);
    }
}

fn is_valid_dreaming_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("dream-") else {
        return false;
    };

    (1..=70).contains(&rest.len())
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
