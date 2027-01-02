//! Message pins, context stats, chat search, and session payload parsers.
use super::http_util::{
    api_error, json_ok, map_session_error, query_params, read_json_body, require_json_mutation,
    require_same_origin,
};
use super::hub::ProjectContext;
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::{read_json_bounded, DEFAULT_JSON_LIMIT};
use codeberg_d::session_search::{json_search, sqlite_search, Scope};
use codeberg_d::session_store::{
    is_valid_message_id, is_valid_session_id, normalize_session_title, BackendKind, ModelSelection,
    SessionPatch,
};
use serde_json::{json, Value};
use std::sync::Arc;

const VALID_EFFORTS: [&str; 8] = [
    "provider-default",
    "none",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
];

pub(crate) async fn handle_chat_search(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let params = query_params(request.uri());
    let scope = match params.get("scope").map(String::as_str) {
        None | Some("") | Some("all") => Scope::All,
        Some("pinned-chats") => Scope::PinnedChats,
        Some("pinned-messages") => Scope::PinnedMessages,
        Some(_) => {
            return text(
                StatusCode::BAD_REQUEST,
                "scope must be all, pinned-chats, or pinned-messages",
            );
        }
    };

    let query = params.get("q").cloned().unwrap_or_default();
    let dir = ctx.sessions_dir.clone();
    let kind = ctx.store.kind();

    let result = tokio::task::spawn_blocking(move || match kind {
        BackendKind::Json => json_search(&dir, &query, scope).map_err(|err| err.to_string()),
        BackendKind::Sqlite => sqlite_search(&dir, &query, scope).map_err(|err| err.to_string()),
    })
    .await;

    match result {
        Ok(Ok(hits)) => json_ok(hits),
        Ok(Err(msg)) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "chat_search_failed",
            &msg,
        ),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "chat_search_failed",
            "Chat search failed.",
        ),
    }
}

pub(crate) async fn handle_pins_collection(
    ctx: &Arc<ProjectContext>,
    request: Request,
    chat_id: &str,
) -> Response {
    if !is_valid_session_id(chat_id) {
        return text(StatusCode::BAD_REQUEST, "invalid session id");
    }

    match *request.method() {
        Method::GET => match ctx.store.meta(chat_id).await {
            Ok(meta) => {
                let ids = meta
                    .and_then(|item| item.pinned_message_ids)
                    .unwrap_or_default();
                json_ok(json!({ "messageIds": ids }))
            }
            Err(err) => map_session_error(err),
        },
        Method::PATCH => {
            if let Err(response) = require_json_mutation(&request, Method::PATCH, "chat changes") {
                return response;
            }

            let _guard = match ctx.gate.try_acquire_write() {
                Ok(guard) => guard,
                Err(err) => return map_session_error(err),
            };

            let body = match read_json_body(request, 8192).await {
                Ok(value) => value,
                Err(response) => return response,
            };

            let message_id = body.get("messageId").and_then(Value::as_str);
            let pinned = body.get("pinned").and_then(Value::as_bool);

            let (Some(message_id), Some(pinned)) = (message_id, pinned) else {
                return text(
                    StatusCode::BAD_REQUEST,
                    "expected a messageId and a pinned boolean",
                );
            };

            if !is_valid_message_id(message_id) {
                return text(
                    StatusCode::BAD_REQUEST,
                    "expected a messageId and a pinned boolean",
                );
            }

            match ctx.store.set_message_pin(chat_id, message_id, pinned).await {
                Ok(Some(ids)) => json_ok(json!({ "messageIds": ids })),
                Ok(None) => text(StatusCode::NOT_FOUND, "chat not found"),
                Err(err) => map_session_error(err),
            }
        }
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

pub(crate) async fn handle_pin_item(
    ctx: &Arc<ProjectContext>,
    request: Request,
    chat_id: &str,
    message_id: &str,
) -> Response {
    if !is_valid_session_id(chat_id) {
        return text(StatusCode::BAD_REQUEST, "invalid session id");
    }

    if !is_valid_message_id(message_id) {
        return text(StatusCode::BAD_REQUEST, "invalid message id");
    }

    let pinned = match *request.method() {
        Method::PUT => true,
        Method::DELETE => false,
        _ => return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    };

    if let Err(response) = require_same_origin(request.headers(), "chat changes") {
        return response;
    }

    let _guard = match ctx.gate.try_acquire_write() {
        Ok(guard) => guard,
        Err(err) => return map_session_error(err),
    };

    match ctx.store.set_message_pin(chat_id, message_id, pinned).await {
        Ok(Some(ids)) => json_ok(json!({ "messageIds": ids })),
        Ok(None) => text(StatusCode::NOT_FOUND, "chat not found"),
        Err(err) => map_session_error(err),
    }
}

pub(crate) async fn get_context_stats(
    ctx: &Arc<ProjectContext>,
    request: Request,
    chat_id: &str,
) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    if !is_valid_session_id(chat_id) {
        return text(StatusCode::BAD_REQUEST, "invalid session id");
    }

    let path = ctx
        .sessions_dir
        .join(".context")
        .join(format!("{chat_id}.json"));
    let data = tokio::task::spawn_blocking(move || {
        read_json_bounded::<Value>(&path, DEFAULT_JSON_LIMIT)
            .ok()
            .flatten()
    })
    .await
    .ok()
    .flatten();

    json_ok(data.unwrap_or(Value::Null))
}

pub(crate) fn parse_model_selection(raw: &Value) -> Option<Option<ModelSelection>> {
    if raw.is_null() {
        return Some(None);
    }

    let obj = raw.as_object()?;
    let key = obj.get("key")?.as_str()?.trim();
    let effort = obj.get("effort")?.as_str()?;

    if key.is_empty() || !VALID_EFFORTS.contains(&effort) {
        return None;
    }

    Some(Some(ModelSelection {
        key: key.to_owned(),
        effort: effort.to_owned(),
    }))
}

pub(crate) fn parse_session_patch(body: &Value) -> Option<SessionPatch> {
    let map = body.as_object()?;
    if map.is_empty() {
        return None;
    }

    let mut patch = SessionPatch::default();
    for (key, value) in map {
        match key.as_str() {
            "title" => {
                let raw = value.as_str()?;
                patch.title = Some(normalize_session_title(raw)?);
            }
            "pinned" => patch.pinned = Some(value.as_bool()?),
            "archived" => patch.archived = Some(value.as_bool()?),
            "read" if value.as_bool() == Some(true) => patch.read = true,
            "model" => patch.model = Some(parse_model_selection(value)?),
            _ => return None,
        }
    }

    Some(patch)
}
