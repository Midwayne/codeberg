//! Standalone `/api/extensions` and `/api/extensions/skills/preview` handlers.
mod mcp_write;
mod toggle;
mod write;

use super::http_util::{
    api_error, json_ok, map_local_view_error, query_params, read_json_body, require_json_mutation,
};
use super::hub::{ProjectContext, RuntimeHub};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::extensions::{list_extensions, preview_skill_files, ExtensionsQuery};
use codeberg_d::platform;
use serde_json::json;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tokio::sync::Mutex;

const SKILL_PREVIEW_BODY_LIMIT: usize = 8 * 1024 * 1024;

static EXTENSION_WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(crate) async fn handle_extensions(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
    request: Request,
) -> Response {
    let path = request.uri().path().to_owned();
    if path == "/api/extensions/skills/preview" {
        return handle_skill_preview(request).await;
    }

    match *request.method() {
        Method::GET => handle_list(hub, ctx).await,
        Method::PATCH => toggle::handle_toggle(hub, ctx, request).await,
        Method::POST => write::handle_add(hub, ctx, request).await,
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

async fn handle_list(hub: &Arc<RuntimeHub>, ctx: &Arc<ProjectContext>) -> Response {
    let query = build_extensions_query(hub, ctx).await;
    let result = tokio::task::spawn_blocking(move || list_extensions(&query, None)).await;

    match result {
        Ok(Ok(listing)) => json_ok(listing),
        Ok(Err(err)) => map_local_view_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "extensions_failed",
            "Could not list extensions.",
        ),
    }
}

async fn handle_skill_preview(request: Request) -> Response {
    match *request.method() {
        Method::POST => {
            if let Err(response) =
                require_json_mutation(&request, Method::POST, "extension changes")
            {
                return response;
            }

            let body = match read_json_body(request, SKILL_PREVIEW_BODY_LIMIT).await {
                Ok(value) => value,
                Err(response) => return response,
            };

            match preview_skill_files(&body) {
                Ok(files) => json_ok(json!({ "files": files })),
                Err(err) => text(
                    StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_REQUEST),
                    &err.message,
                ),
            }
        }
        Method::GET => {
            let params = query_params(request.uri());
            let payload = match (params.get("filename"), params.get("content")) {
                (Some(filename), Some(content)) => json!({
                    "files": [{ "filename": filename, "content": content }]
                }),
                _ => {
                    return text(
                        StatusCode::BAD_REQUEST,
                        "Provide filename and content or POST JSON skill files.",
                    );
                }
            };

            match preview_skill_files(&payload) {
                Ok(files) => json_ok(json!({ "files": files })),
                Err(err) => text(
                    StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_REQUEST),
                    &err.message,
                ),
            }
        }
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

pub(super) fn extension_write_lock() -> &'static Mutex<()> {
    EXTENSION_WRITE_LOCK.get_or_init(|| Mutex::new(()))
}

pub(super) async fn build_extensions_query(
    hub: &Arc<RuntimeHub>,
    ctx: &Arc<ProjectContext>,
) -> ExtensionsQuery {
    let indexed_roots = project_roots(hub, &ctx.project_id).await;

    ExtensionsQuery {
        user_home: hub.env.user_home.clone(),
        codeberg_home: hub.home.clone(),
        project_home: Some(ctx.project_dir.clone()),
        indexed_roots,
        cwd: ctx.project_dir.clone(),
        env: hub.env.extensions_env.clone(),
    }
}

pub(super) fn map_io_error(err: io::Error, fallback: &str) -> Response {
    if platform::is_symlink_error(&err) {
        return api_error(StatusCode::CONFLICT, "symlink_refused", &err.to_string());
    }

    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "extensions_write_failed",
        fallback,
    )
}

async fn project_roots(hub: &Arc<RuntimeHub>, project_id: &str) -> Vec<PathBuf> {
    let Some(catalog) = hub.catalog_json().await else {
        return Vec::new();
    };

    catalog["projects"]
        .as_array()
        .and_then(|list| list.iter().find(|item| item["id"] == project_id))
        .and_then(|project| project["roots"].as_array())
        .map(|roots| {
            roots
                .iter()
                .filter_map(|repo| repo["root"].as_str().map(PathBuf::from))
                .collect()
        })
        .unwrap_or_default()
}
