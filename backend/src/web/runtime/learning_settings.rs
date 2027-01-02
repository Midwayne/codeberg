//! Handlers for `/api/learning`, `/api/learning/settings`, and `/api/learning/status`.

use super::http_util::{api_error, json_ok, read_json_body, DEFAULT_BODY_LIMIT};
use super::hub::ProjectContext;
use super::learning::{
    blocking_json, map_learning_error, require_learning_write, wake_learning_worker,
};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::learning::{read_learning_settings, read_learning_status_with_worker};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub(super) async fn handle_overview(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let root = ctx.learning_dir.clone();
    let worker_processing = ctx
        .learning_worker
        .as_ref()
        .is_some_and(|worker| worker.is_processing());

    blocking_json(move || {
        let settings = read_learning_settings(&root)?.settings;
        let status = read_learning_status_with_worker(&root, None, worker_processing)?;

        Ok(json!({ "settings": settings, "status": status }))
    })
    .await
}

pub(super) async fn handle_settings(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    match *request.method() {
        Method::GET => {
            let root = ctx.learning_dir.clone();

            blocking_json(move || {
                let view = read_learning_settings(&root)?;
                Ok(serde_json::to_value(view.settings).unwrap_or(Value::Null))
            })
            .await
        }
        Method::PUT | Method::PATCH => {
            if let Err(resp) = require_learning_write(&request, "settings changes", true) {
                return resp;
            }

            let patch = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
                Ok(val) => val,
                Err(resp) => return resp,
            };

            let learning = Arc::clone(&ctx.learning);
            let result =
                tokio::task::spawn_blocking(move || learning.update_settings(&patch)).await;

            match result {
                Ok(Ok(settings)) => {
                    wake_learning_worker(ctx);
                    json_ok(settings)
                }
                Ok(Err(err)) => map_learning_error(err),
                Err(_) => api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "learning_failed",
                    "Could not save learning settings.",
                ),
            }
        }
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

pub(super) async fn handle_status(
    ctx: &Arc<ProjectContext>,
    request: Request,
    params: &HashMap<String, String>,
) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let root = ctx.learning_dir.clone();
    let activity = params.get("view").map(String::as_str) == Some("activity");
    let job_id = params.get("job_id").cloned();
    let worker_processing = ctx
        .learning_worker
        .as_ref()
        .is_some_and(|worker| worker.is_processing());

    blocking_json(move || {
        if activity {
            let status = read_learning_status_with_worker(&root, None, worker_processing)?;
            let working = status["working"].as_bool().unwrap_or(false);

            return Ok(json!({ "working": working }));
        }

        read_learning_status_with_worker(&root, job_id.as_deref(), worker_processing)
    })
    .await
}
