//! Standalone `/api/settings/resources` and `/api/settings/cleanup` handlers.
use super::cleanup_scan::{collect_old_chats, parse_categories, scan_learning_files};
use super::http_util::{
    api_error, json_ok, map_session_error, query_params, read_json_body, require_json_mutation,
    DEFAULT_BODY_LIMIT,
};
use super::hub::{ProjectContext, RuntimeHub};
use crate::web::{text, JSON_HEADERS};
use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use codeberg_d::platform;
use codeberg_d::schedules::now_unix_ms;
use serde_json::{json, Value};
use std::io;
use std::path::Path;
use std::sync::Arc;
use tower::ServiceExt;

const MS_PER_DAY: i64 = 86_400_000;

pub(crate) async fn handle_resources(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let params = query_params(request.uri());
    let after = match params.get("after") {
        None => 0u64,
        Some(raw) => match raw.parse::<u64>() {
            Ok(val) => val,
            Err(_) => return text(StatusCode::BAD_REQUEST, "invalid history cursor"),
        },
    };

    let Ok(req) = Request::get(format!("/resources?after={after}")).body(Body::empty()) else {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "resources_failed",
            "Could not query resources.",
        );
    };

    let Ok(resp) = hub.daemon_app.clone().oneshot(req).await;

    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), DEFAULT_BODY_LIMIT)
        .await
        .unwrap_or_default();

    (status, JSON_HEADERS, bytes).into_response()
}

pub(crate) async fn handle_cleanup(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    request: Request,
) -> Response {
    match *request.method() {
        Method::GET => preview_cleanup(ctx, request).await,
        Method::POST => execute_cleanup(hub, ctx, request).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

async fn preview_cleanup(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    let params = query_params(request.uri());
    let days = match params.get("olderThanDays") {
        None => 30u64,
        Some(raw) => match raw.parse::<u64>() {
            Ok(val) if val <= 36_500 => val,
            _ => return text(StatusCode::BAD_REQUEST, "invalid cleanup age"),
        },
    };

    let cutoff = now_unix_ms().saturating_sub((days as i64).saturating_mul(MS_PER_DAY));
    let chat_candidates = collect_old_chats(ctx, cutoff).await;
    let learning_dir = ctx.learning_dir.clone();

    let (knowledge, training) = tokio::task::spawn_blocking(move || {
        (
            scan_learning_files(&learning_dir, "knowledge", cutoff),
            scan_learning_files(&learning_dir, "training", cutoff),
        )
    })
    .await
    .unwrap_or_default();

    let categories = json!([
        {
            "category": "chats",
            "count": chat_candidates.len(),
            "bytes": chat_candidates.iter().map(|(_, bytes)| *bytes).sum::<u64>(),
        },
        {
            "category": "knowledge",
            "count": knowledge.len(),
            "bytes": knowledge.iter().map(|item| item.size).sum::<u64>(),
        },
        {
            "category": "training",
            "count": training.len(),
            "bytes": training.iter().map(|item| item.size).sum::<u64>(),
        },
    ]);

    json_ok(json!({
        "categories": categories,
        "cutoff": cutoff,
        "olderThanDays": days,
    }))
}

async fn execute_cleanup(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    request: Request,
) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "cleanup") {
        return response;
    }

    let body = match read_json_body(request, 8192).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let Some(days) = body
        .get("olderThanDays")
        .and_then(Value::as_u64)
        .filter(|&val| val <= 36_500)
    else {
        return text(StatusCode::BAD_REQUEST, "invalid cleanup age");
    };

    let Some(categories) = parse_categories(body.get("categories")) else {
        return text(
            StatusCode::BAD_REQUEST,
            "Select one or more valid cleanup categories.",
        );
    };

    let _cleanup_guard = match ctx.gate.try_acquire_cleanup() {
        Ok(guard) => guard,
        Err(err) => return map_session_error(err),
    };

    let cutoff = now_unix_ms().saturating_sub((days as i64).saturating_mul(MS_PER_DAY));
    let mut deleted: u64 = 0;
    let mut failed: u64 = 0;
    let mut bytes_freed: u64 = 0;
    let mut deleted_chat_ids = Vec::new();

    if categories.iter().any(|c| c == "chats") {
        for (chat_id, _) in collect_old_chats(ctx, cutoff).await {
            match ctx.store.remove_older(&chat_id, cutoff).await {
                Ok(Some(freed)) => {
                    deleted += 1;
                    bytes_freed = bytes_freed.saturating_add(freed);
                    deleted_chat_ids.push(chat_id);
                }
                Ok(None) => {}
                Err(_) => failed += 1,
            }
        }
    }

    let learning_cats: Vec<String> = categories
        .iter()
        .filter(|c| c.as_str() != "chats")
        .cloned()
        .collect();

    if !learning_cats.is_empty() {
        let learning_dir = ctx.learning_dir.clone();
        let (fs_deleted, fs_failed, fs_bytes) = tokio::task::spawn_blocking(move || {
            let mut d = 0u64;
            let mut f = 0u64;
            let mut b = 0u64;

            for cat in &learning_cats {
                for target in scan_learning_files(&learning_dir, cat, cutoff) {
                    match unlink_cleanup_target(&target.path) {
                        Ok(Some(_)) => {
                            d += 1;
                            b = b.saturating_add(target.size);
                        }
                        Ok(None) => {}
                        Err(_) => f += 1,
                    }
                }
            }

            (d, f, b)
        })
        .await
        .unwrap_or((0, 0, 0));

        deleted += fs_deleted;
        failed += fs_failed;
        bytes_freed = bytes_freed.saturating_add(fs_bytes);
    }

    if let Ok(req) = Request::post("/resources/refresh").body(Body::empty()) {
        let _ = hub.daemon_app.clone().oneshot(req).await;
    }

    json_ok(json!({
        "deleted": deleted,
        "failed": failed,
        "bytesFreed": bytes_freed,
        "categories": categories,
        "deletedChatIds": deleted_chat_ids,
    }))
}

fn unlink_cleanup_target(path: &Path) -> io::Result<Option<platform::EntryMeta>> {
    let Some(parent) = path.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "missing parent directory",
        ));
    };

    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid cleanup filename",
        ));
    };

    let dir = match platform::open_dir_nofollow(parent) {
        Ok(dir) => dir,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };

    platform::unlink_nofollow(&dir, file_name)
}
