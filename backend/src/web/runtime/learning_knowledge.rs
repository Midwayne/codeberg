//! Handlers for dreaming, codebase study, knowledge findings, and portable memory routes.

use super::http_util::{json_ok, json_status, read_json_body, DEFAULT_BODY_LIMIT};
use super::hub::ProjectContext;
use super::learning::{
    blocking_json, blocking_optional, knowledge_unavailable, map_learning_error,
    require_learning_write,
};
use crate::web::text;
use axum::extract::Request;
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use codeberg_d::local_views::learning::{
    read_codebase_study_status, read_dreaming_dashboard, read_dreaming_report,
    read_knowledge_findings,
};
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
            Method::GET => {
                let root = ctx.learning_dir.clone();
                blocking_json(move || read_dreaming_dashboard(&root)).await
            }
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
        Method::GET => {
            let root = ctx.learning_dir.clone();
            blocking_optional(
                move || read_dreaming_report(&root, &id),
                "dreaming report not found",
            )
            .await
        }
        Method::POST => post_dreaming_decision(ctx, request, &id).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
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
            blocking_json(move || read_codebase_study_status(&root, true)).await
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
    blocking_json(move || {
        let findings = read_knowledge_findings(&root)?;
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
        Ok(value) => json_status(StatusCode::ACCEPTED, value),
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
        Ok(value) => json_ok(value),
        Err(err) => map_learning_error(err),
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
