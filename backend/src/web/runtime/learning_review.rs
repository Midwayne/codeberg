//! Handlers for `GET /api/learning/review` and `GET`/`POST /api/learning/review/:id`.

use super::http_util::{api_error, json_status, read_json_body, DEFAULT_BODY_LIMIT};
use super::hub::ProjectContext;
use super::learning::{
    blocking_json, blocking_optional, map_learning_error, require_learning_write,
};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::learning::{read_review_candidate, read_review_dashboard};
use codeberg_learning::learning::is_valid_hex_id;
use serde_json::Value;
use std::sync::Arc;

const ALLOWED_ORACLE_FIELDS: [&str; 6] = [
    "files",
    "symbols",
    "repositories",
    "dependency_path",
    "verified_negatives",
    "notes",
];

pub(super) async fn handle_review(
    ctx: &Arc<ProjectContext>,
    request: Request,
    path: &str,
) -> Response {
    if path == "/api/learning/review" {
        if *request.method() != Method::GET {
            return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        }

        let root = ctx.learning_dir.clone();
        return blocking_json(move || {
            let dashboard = read_review_dashboard(&root)?;
            Ok(serde_json::to_value(dashboard).unwrap_or(Value::Null))
        })
        .await;
    }

    let id = path
        .strip_prefix("/api/learning/review/")
        .unwrap_or_default()
        .to_owned();

    if !is_valid_hex_id(&id, "example-") {
        return text(StatusCode::BAD_REQUEST, "invalid example id");
    }

    match *request.method() {
        Method::GET => {
            let root = ctx.learning_dir.clone();
            blocking_optional(
                move || read_review_candidate(&root, &id),
                "candidate not found",
            )
            .await
        }
        Method::POST => post_review_decision(ctx, request, id).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

async fn post_review_decision(ctx: &Arc<ProjectContext>, request: Request, id: String) -> Response {
    if let Err(resp) = require_learning_write(&request, "review changes", true) {
        return resp;
    }

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(val) => val,
        Err(resp) => return resp,
    };

    let Some(decision) = body
        .get("decision")
        .and_then(Value::as_str)
        .filter(|d| matches!(*d, "training" | "eval" | "dismiss"))
        .map(str::to_owned)
    else {
        return text(StatusCode::BAD_REQUEST, "invalid review decision");
    };

    let oracle = match body.get("oracle") {
        None => None,
        Some(raw) => match validate_oracle(raw) {
            Some(valid) => Some(valid),
            None => return text(StatusCode::BAD_REQUEST, "invalid reviewed evidence"),
        },
    };

    let learning = Arc::clone(&ctx.learning);
    let result =
        tokio::task::spawn_blocking(move || learning.review_candidate(&id, &decision, oracle))
            .await;

    match result {
        Ok(Ok(value)) => {
            super::learning::wake_learning_worker(ctx);
            json_status(StatusCode::CREATED, value)
        }
        Ok(Err(err)) => map_learning_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "review_failed",
            "Could not apply review decision.",
        ),
    }
}

fn validate_oracle(input: &Value) -> Option<Value> {
    let fields = input.as_object()?;

    if fields.is_empty() {
        return None;
    }

    for (key, value) in fields {
        if !ALLOWED_ORACLE_FIELDS.contains(&key.as_str()) {
            return None;
        }

        if key == "notes" {
            let text = value.as_str()?;

            if text.trim().is_empty() || text.len() > 4_000 {
                return None;
            }
        } else {
            let arr = value.as_array()?;

            if arr.len() > 50 {
                return None;
            }

            let all_valid = arr.iter().all(|item| {
                item.as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 500)
            });

            if !all_valid {
                return None;
            }
        }
    }

    Some(input.clone())
}
