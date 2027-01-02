//! Standalone saved-session collection and item CRUD handlers.
use super::http_util::{
    json_ok, map_session_error, no_content, query_params, read_json_body, require_json_mutation,
    require_same_origin, CHAT_BODY_LIMIT, DEFAULT_BODY_LIMIT,
};
use super::hub::{ProjectContext, RuntimeHub};
use super::session_extras::{
    get_context_stats, handle_pin_item, handle_pins_collection, parse_model_selection,
    parse_session_patch,
};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::session_store::{is_valid_session_id, UpsertInput};
use percent_encoding::percent_decode_str;
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) use super::session_extras::handle_chat_search;

pub(crate) async fn handle_sessions(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    request: Request,
) -> Response {
    let raw_tail = request
        .uri()
        .path()
        .strip_prefix("/api/sessions")
        .unwrap_or_default()
        .trim_start_matches('/');

    let Ok(rest) = percent_decode_str(raw_tail).decode_utf8().map(String::from) else {
        return text(StatusCode::BAD_REQUEST, "invalid session id");
    };

    if rest.is_empty() {
        return list_sessions(ctx, request).await;
    }

    if let Some(chat_id) = rest.strip_suffix("/context") {
        return get_context_stats(ctx, request, chat_id).await;
    }

    if let Some(chat_id) = rest.strip_suffix("/pins") {
        return handle_pins_collection(ctx, request, chat_id).await;
    }

    if let Some((chat_id, message_id)) = split_pin_item(&rest) {
        return handle_pin_item(ctx, request, chat_id, message_id).await;
    }

    if !is_valid_session_id(&rest) {
        return text(StatusCode::BAD_REQUEST, "invalid session id");
    }

    match *request.method() {
        Method::GET => get_session(ctx, request, &rest).await,
        Method::PUT => save_session(ctx, request, &rest).await,
        Method::PATCH => patch_session(ctx, request, &rest).await,
        Method::DELETE => delete_session(hub, ctx, request, &rest).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

async fn list_sessions(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let params = query_params(request.uri());
    let query = params
        .get("q")
        .map(|value| value.trim().to_lowercase())
        .unwrap_or_default();

    let list = match ctx.store.list().await {
        Ok(items) => items,
        Err(err) => return map_session_error(err),
    };

    if query.is_empty() {
        return json_ok(list);
    }

    let filtered: Vec<_> = list
        .into_iter()
        .filter(|item| item.title.to_lowercase().contains(&query))
        .collect();

    json_ok(filtered)
}

async fn get_session(ctx: &Arc<ProjectContext>, request: Request, id: &str) -> Response {
    let params = query_params(request.uri());
    let record = if let Some(offset_raw) = params.get("offset") {
        let Ok(offset) = offset_raw.parse::<usize>() else {
            return text(StatusCode::BAD_REQUEST, "invalid page");
        };

        let limit = match params.get("limit") {
            None => 100usize,
            Some(raw) => match raw.parse::<usize>() {
                Ok(val) if val >= 1 => val,
                _ => return text(StatusCode::BAD_REQUEST, "invalid page"),
            },
        };

        ctx.store.page(id, offset, limit).await
    } else {
        ctx.store.load(id).await
    };

    match record {
        Ok(Some(found)) => json_ok(found),
        Ok(None) => text(StatusCode::NOT_FOUND, "not found"),
        Err(err) => map_session_error(err),
    }
}

async fn save_session(ctx: &Arc<ProjectContext>, request: Request, id: &str) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::PUT, "chat changes") {
        return response;
    }

    let _guard = match ctx.gate.try_acquire_write() {
        Ok(guard) => guard,
        Err(err) => return map_session_error(err),
    };

    let body = match read_json_body(request, CHAT_BODY_LIMIT).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let messages = body
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| Some("New chat".to_owned()));

    let parent_id = body
        .get("parentId")
        .and_then(Value::as_str)
        .filter(|parent| *parent != id && is_valid_session_id(parent))
        .map(str::to_owned);

    let model = match body.get("model") {
        None => None,
        Some(raw) => match parse_model_selection(raw) {
            Some(selection) => Some(selection),
            None => {
                return text(
                    StatusCode::BAD_REQUEST,
                    "model must have a key and a known effort, or be null",
                );
            }
        },
    };

    if let Some(ref parent) = parent_id {
        let existing = match ctx.store.meta(id).await {
            Ok(meta) => meta,
            Err(err) => return map_session_error(err),
        };

        if existing.and_then(|item| item.parent_id).as_deref() != Some(parent.as_str()) {
            match ctx.store.meta(parent).await {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return text(
                        StatusCode::NOT_FOUND,
                        "parent conversation not found in this project",
                    );
                }
                Err(err) => return map_session_error(err),
            }
        }
    }

    let parent_for_hooks = parent_id.clone();
    let messages_for_learning = messages.clone();
    let input = UpsertInput {
        id: id.to_owned(),
        messages,
        title,
        parent_id,
        model,
        ..Default::default()
    };

    match ctx.store.upsert(input).await {
        Ok(_) => {
            if let Some(parent) = parent_for_hooks.clone() {
                let canvas = ctx.canvas.clone();
                let chat_id = id.to_owned();
                let _ =
                    tokio::task::spawn_blocking(move || canvas.fork_chat_scene(&chat_id, &parent))
                        .await;
            }

            if !messages_for_learning.is_empty() && ctx.learning.env_enabled() {
                let repos: Vec<codeberg_learning::learning::RepositoryVersion> =
                    codeberg_learning::knowledge::capture_repositories(&ctx.project_roots)
                        .await
                        .into_iter()
                        .map(|repo| codeberg_learning::learning::RepositoryVersion {
                            path: repo.path,
                            branch: repo.branch,
                            commit: repo.commit,
                        })
                        .collect();
                let learning = Arc::clone(&ctx.learning);
                let chat_id = id.to_owned();
                let _ = tokio::task::spawn_blocking(move || {
                    learning.record_session_with_parent(
                        &chat_id,
                        &messages_for_learning,
                        &repos,
                        parent_for_hooks.as_deref(),
                    )
                })
                .await;
            }

            json_ok(json!({ "ok": true }))
        }
        Err(err) => map_session_error(err),
    }
}

async fn patch_session(ctx: &Arc<ProjectContext>, request: Request, id: &str) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::PATCH, "chat changes") {
        return response;
    }

    let _guard = match ctx.gate.try_acquire_write() {
        Ok(guard) => guard,
        Err(err) => return map_session_error(err),
    };

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let Some(patch) = parse_session_patch(&body) else {
        return text(
            StatusCode::BAD_REQUEST,
            "expected a title, pinned and archived booleans, a model, and/or read: true",
        );
    };

    match ctx.store.patch(id, patch).await {
        Ok(Some(_)) => json_ok(json!({ "ok": true })),
        Ok(None) => text(StatusCode::NOT_FOUND, "not found"),
        Err(err) => map_session_error(err),
    }
}

async fn delete_session(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    request: Request,
    id: &str,
) -> Response {
    if let Err(response) = require_same_origin(request.headers(), "chat deletions") {
        return response;
    }

    let _guard = match ctx.gate.try_acquire_write() {
        Ok(guard) => guard,
        Err(err) => return map_session_error(err),
    };

    if ctx.scheduler.busy() {
        return text(
            StatusCode::CONFLICT,
            "Scheduled work is being admitted. Retry deleting this chat shortly.",
        );
    }

    if ctx.scheduler.background().has_active(id) {
        return text(
            StatusCode::CONFLICT,
            "Cancel background tools before deleting their chat.",
        );
    }

    if let Ok(Some(run)) = ctx.runs.find(id, None).await {
        if !run.is_settled() {
            return text(
                StatusCode::CONFLICT,
                "Stop this search before deleting its chat.",
            );
        }
    }

    match ctx.store.remove(id).await {
        Ok(()) => {
            hub.browsers.close_chat(&ctx.project_id, id).await;
            no_content()
        }
        Err(err) => map_session_error(err),
    }
}

fn split_pin_item(rest: &str) -> Option<(&str, &str)> {
    let (chat_id, tail) = rest.split_once("/pins/")?;
    if chat_id.is_empty() || tail.is_empty() || tail.contains('/') {
        return None;
    }

    Some((chat_id, tail))
}
