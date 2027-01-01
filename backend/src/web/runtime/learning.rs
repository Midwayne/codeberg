//! Full Knowledge and Learning HTTP route dispatcher over `local_views::learning` and `codeberg-learning`.

use super::http_util::{
    api_error, json_ok, json_status, map_local_view_error, query_params, require_same_origin,
};
use super::hub::ProjectContext;
use super::learning_evals::handle_evaluations;
use super::learning_feedback::handle_feedback;
use super::learning_knowledge::{
    handle_codebase, handle_dreaming, handle_knowledge, handle_portable,
};
use super::learning_review::handle_review;
use super::learning_settings::{handle_overview, handle_settings, handle_status};
use crate::web::{accepts_json, text};
use axum::extract::Request;
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use codeberg_d::local_views::learning::{export_dataset_jsonl, EXPORT_TYPES};
use codeberg_learning::LearningError;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use time::OffsetDateTime;

pub(crate) async fn handle_learning(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let params = query_params(request.uri());

    if path == "/api/learning" {
        return handle_overview(ctx, request).await;
    }

    if path == "/api/learning/settings" {
        return handle_settings(ctx, request).await;
    }

    if path == "/api/learning/status" {
        return handle_status(ctx, request, &params).await;
    }

    if path == "/api/learning/feedback" {
        return handle_feedback(ctx, request, &params).await;
    }

    if path == "/api/learning/review" || path.starts_with("/api/learning/review/") {
        return handle_review(ctx, request, &path).await;
    }

    if path == "/api/learning/evaluations" || path.starts_with("/api/learning/evaluations/") {
        return handle_evaluations(ctx, request, &path).await;
    }

    if path == "/api/learning/dreaming" || path.starts_with("/api/learning/dreaming/") {
        return handle_dreaming(ctx, request, &path).await;
    }

    if path == "/api/learning/codebase" {
        return handle_codebase(ctx, request).await;
    }

    if path == "/api/learning/knowledge" {
        return handle_knowledge(ctx, request).await;
    }

    if path == "/api/learning/portable" || path == "/api/learning/portable/status" {
        return handle_portable(ctx, request, &path, &params).await;
    }

    if path == "/api/learning/export" {
        if *request.method() != Method::GET {
            return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        }

        let kind = params.get("type").map(String::as_str).unwrap_or("");
        return handle_export(ctx.learning_dir.clone(), kind).await;
    }

    text(StatusCode::NOT_FOUND, "not found")
}

pub(super) fn require_learning_write(
    request: &Request,
    action: &str,
    need_json: bool,
) -> Result<(), Response> {
    require_same_origin(request.headers(), action)?;

    if need_json && !accepts_json(request.headers()) {
        return Err(text(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "application/json required",
        ));
    }

    Ok(())
}

pub(super) fn map_learning_error(err: LearningError) -> Response {
    let status =
        StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    json_status(
        status,
        json!({ "code": err.code(), "message": err.to_string(), "error": err.to_string() }),
    )
}

pub(super) fn knowledge_unavailable() -> Response {
    api_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "knowledge_controller_unavailable",
        "Knowledge controller is not initialized for this project runtime.",
    )
}

pub(super) async fn blocking_json<F>(work: F) -> Response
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

pub(super) async fn blocking_optional<F>(work: F, missing_msg: &'static str) -> Response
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
