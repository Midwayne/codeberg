//! Read-only Knowledge and Learning views served directly via `local_views::learning`.
use super::http_util::{api_error, json_ok, map_local_view_error, query_params};
use super::hub::ProjectContext;
use crate::web::text;
use axum::extract::Request;
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use codeberg_d::local_views::learning::{
    export_dataset_jsonl, read_codebase_study_status, read_conversation_feedback,
    read_dreaming_dashboard, read_dreaming_report, read_evaluation_report,
    read_evaluations_dashboard, read_knowledge_findings, read_learning_settings,
    read_learning_status, read_review_candidate, read_review_dashboard, EXPORT_TYPES,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use time::OffsetDateTime;

pub(crate) async fn handle_learning(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let path = request.uri().path().to_owned();
    let params = query_params(request.uri());
    let root = ctx.learning_dir.clone();

    if path == "/api/learning" {
        return blocking_json(move || {
            let settings = read_learning_settings(&root)?.settings;
            let status = read_learning_status(&root, None)?;
            Ok(json!({ "settings": settings, "status": status }))
        })
        .await;
    }

    if path == "/api/learning/settings" {
        return blocking_json(move || {
            let view = read_learning_settings(&root)?;
            Ok(serde_json::to_value(view.settings).unwrap_or(Value::Null))
        })
        .await;
    }

    if path == "/api/learning/status" {
        let activity = params.get("view").map(String::as_str) == Some("activity");
        let job_id = params.get("job_id").cloned();

        return blocking_json(move || {
            if activity {
                let status = read_learning_status(&root, None)?;
                let working = status["working"].as_bool().unwrap_or(false);
                return Ok(json!({ "working": working }));
            }

            read_learning_status(&root, job_id.as_deref())
        })
        .await;
    }

    if path == "/api/learning/review" {
        return blocking_json(move || {
            let dashboard = read_review_dashboard(&root)?;
            Ok(serde_json::to_value(dashboard).unwrap_or(Value::Null))
        })
        .await;
    }

    if let Some(id) = path.strip_prefix("/api/learning/review/") {
        let id = id.to_owned();
        return blocking_optional(
            move || read_review_candidate(&root, &id),
            "example not found",
        )
        .await;
    }

    if path == "/api/learning/evaluations" {
        return blocking_json(move || read_evaluations_dashboard(&root)).await;
    }

    if let Some(id) = path.strip_prefix("/api/learning/evaluations/") {
        let id = id.to_owned();
        return blocking_optional(
            move || read_evaluation_report(&root, &id),
            "evaluation report not found",
        )
        .await;
    }

    if path == "/api/learning/feedback" {
        let conv = params.get("conversation_id").cloned().unwrap_or_default();
        let msg = params.get("message_id").cloned();
        return blocking_json(move || read_conversation_feedback(&root, &conv, msg.as_deref()))
            .await;
    }

    if path == "/api/learning/dreaming" {
        return blocking_json(move || read_dreaming_dashboard(&root)).await;
    }

    if let Some(id) = path.strip_prefix("/api/learning/dreaming/") {
        let id = id.to_owned();
        return blocking_optional(
            move || read_dreaming_report(&root, &id),
            "dreaming report not found",
        )
        .await;
    }

    if path == "/api/learning/codebase" {
        return blocking_json(move || read_codebase_study_status(&root, true)).await;
    }

    if path == "/api/learning/knowledge" {
        return blocking_json(move || {
            let findings = read_knowledge_findings(&root)?;
            Ok(serde_json::to_value(findings).unwrap_or(Value::Null))
        })
        .await;
    }

    if path == "/api/learning/export" {
        return handle_export(root, params.get("type").map(String::as_str).unwrap_or("")).await;
    }

    text(StatusCode::NOT_FOUND, "not found")
}

async fn handle_export(root: PathBuf, kind: &str) -> Response {
    if !EXPORT_TYPES.contains(&kind) {
        return text(
            StatusCode::BAD_REQUEST,
            &format!("type must be one of: {}", EXPORT_TYPES.join(", ")),
        );
    }

    let kind_owned = kind.to_owned();
    let result =
        tokio::task::spawn_blocking(move || export_dataset_jsonl(&root, &kind_owned)).await;

    match result {
        Ok(Ok(body)) => {
            let day = OffsetDateTime::now_utc().date().to_string();
            let disposition = format!("attachment; filename=\"codeberg-{kind}-{day}.jsonl\"");
            (
                StatusCode::OK,
                [
                    (header::CACHE_CONTROL, "no-store".to_owned()),
                    (
                        header::CONTENT_TYPE,
                        "application/x-ndjson; charset=utf-8".to_owned(),
                    ),
                    (header::CONTENT_DISPOSITION, disposition),
                ],
                body,
            )
                .into_response()
        }
        Ok(Err(err)) => map_local_view_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "export_failed",
            "Dataset export failed.",
        ),
    }
}

async fn blocking_json<F>(work: F) -> Response
where
    F: FnOnce() -> codeberg_d::local_views::LocalViewResult<Value> + Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => json_ok(value),
        Ok(Err(err)) => map_local_view_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "learning_failed",
            "Could not load learning view.",
        ),
    }
}

async fn blocking_optional<F>(work: F, missing_msg: &'static str) -> Response
where
    F: FnOnce() -> codeberg_d::local_views::LocalViewResult<Option<Value>> + Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(Some(value))) => json_ok(value),
        Ok(Ok(None)) => text(StatusCode::NOT_FOUND, missing_msg),
        Ok(Err(err)) => map_local_view_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "learning_failed",
            "Could not load learning view.",
        ),
    }
}
