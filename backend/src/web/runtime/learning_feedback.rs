//! Handlers for `GET` and `POST /api/learning/feedback`.

use super::http_util::{api_error, json_status, read_json_body, DEFAULT_BODY_LIMIT};
use super::hub::ProjectContext;
use super::learning::{
    blocking_json, map_learning_error, require_learning_write, wake_learning_worker,
};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::learning::read_conversation_feedback;
use codeberg_learning::knowledge::capture_repositories;
use codeberg_learning::learning::{
    is_valid_session_id, validate_feedback, FeedbackSubmission, RepositoryVersion,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

pub(super) async fn handle_feedback(
    ctx: &Arc<ProjectContext>,
    request: Request,
    params: &HashMap<String, String>,
) -> Response {
    match *request.method() {
        Method::GET => {
            let root = ctx.learning_dir.clone();
            let conv = params.get("conversation_id").cloned().unwrap_or_default();
            let msg = params.get("message_id").cloned();

            blocking_json(move || read_conversation_feedback(&root, &conv, msg.as_deref())).await
        }
        Method::POST => post_feedback(ctx, request).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

async fn post_feedback(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if let Err(resp) = require_learning_write(&request, "feedback changes", true) {
        return resp;
    }

    if !ctx.learning.env_enabled() {
        return text(
            StatusCode::CONFLICT,
            "Learning is paused by CODEBERG_LEARNING_USE.",
        );
    }

    match ctx.learning.settings() {
        Ok(settings) if settings.enabled && settings.history && settings.history_capture => {}
        Ok(_) => {
            return text(
                StatusCode::CONFLICT,
                "Learning history is paused. Enable it in Settings.",
            );
        }
        Err(err) => return map_learning_error(err),
    }

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(val) => val,
        Err(resp) => return resp,
    };

    let Some(submission) = parse_feedback_submission(&body) else {
        return text(StatusCode::BAD_REQUEST, "invalid feedback");
    };

    let session = match ctx.store.load(&submission.conversation_id).await {
        Ok(Some(record)) => record,
        Ok(None) => return text(StatusCode::NOT_FOUND, "conversation not found"),
        Err(_) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "session_load_failed",
                "Could not load conversation.",
            );
        }
    };

    let repos: Vec<RepositoryVersion> = capture_repositories(&ctx.project_roots)
        .await
        .into_iter()
        .map(|repo| RepositoryVersion {
            path: repo.path,
            branch: repo.branch,
            commit: repo.commit,
        })
        .collect();

    let learning = Arc::clone(&ctx.learning);
    let conv_id = session.id;
    let messages = session.messages;
    let parent_id = session.parent_id;

    let result = tokio::task::spawn_blocking(move || {
        learning.record_session_with_parent(&conv_id, &messages, &repos, parent_id.as_deref())?;
        learning.submit_feedback(&submission)
    })
    .await;

    match result {
        Ok(Ok(payload)) => {
            wake_learning_worker(ctx);
            json_status(StatusCode::CREATED, payload)
        }
        Ok(Err(err)) => map_learning_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "feedback_failed",
            "Could not save feedback.",
        ),
    }
}

fn parse_feedback_submission(body: &Value) -> Option<FeedbackSubmission> {
    let conversation_id = body.get("conversation_id").and_then(Value::as_str)?;
    let message_id = body.get("message_id").and_then(Value::as_str)?;
    let rating_u64 = body.get("rating").and_then(Value::as_u64)?;
    let label = body.get("label").and_then(Value::as_str)?;

    if !is_valid_session_id(conversation_id) || message_id.is_empty() || rating_u64 > 3 {
        return None;
    }

    let rating = rating_u64 as u8;
    validate_feedback(rating, label).ok()?;

    let reason = body
        .get("reason")
        .and_then(Value::as_str)
        .map(str::to_owned);

    Some(FeedbackSubmission {
        conversation_id: conversation_id.to_owned(),
        message_id: message_id.to_owned(),
        rating,
        label: label.to_owned(),
        reason,
    })
}
