//! Standalone `/api/settings/canvas` and `/api/canvas/*` handlers with ETag support.
use super::http_util::{
    api_error, json_ok, json_status, map_local_view_error, query_params, read_json_body,
    require_json_mutation, require_same_origin, CANVAS_BODY_LIMIT,
};
use super::hub::ProjectContext;
use crate::web::text;
use axum::extract::Request;
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) async fn handle_canvas_settings(
    ctx: &Arc<ProjectContext>,
    request: Request,
) -> Response {
    if let Err(response) = require_same_origin(request.headers(), "canvas changes") {
        return response;
    }

    match *request.method() {
        Method::GET => {
            let canvas = ctx.canvas.clone();
            match tokio::task::spawn_blocking(move || canvas.settings()).await {
                Ok(Ok(settings)) => json_ok(settings),
                Ok(Err(err)) => map_local_view_error(err),
                Err(_) => api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "canvas_unavailable",
                    "Canvas unavailable. Retry.",
                ),
            }
        }
        Method::PUT => {
            if let Err(response) = require_json_mutation(&request, Method::PUT, "canvas changes") {
                return response;
            }

            let body = match read_json_body(request, 8192).await {
                Ok(value) => value,
                Err(response) => return response,
            };

            let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
                return json_status(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "enabled must be a boolean." }),
                );
            };

            let canvas = ctx.canvas.clone();
            match tokio::task::spawn_blocking(move || canvas.configure(enabled)).await {
                Ok(Ok(settings)) => json_ok(settings),
                Ok(Err(err)) => map_local_view_error(err),
                Err(_) => api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "canvas_unavailable",
                    "Canvas unavailable. Retry.",
                ),
            }
        }
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

pub(crate) async fn handle_canvas_route(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if let Err(response) = require_same_origin(request.headers(), "canvas changes") {
        return response;
    }

    let path = request.uri().path().to_owned();
    let params = query_params(request.uri());
    let chat_id = if path == "/api/canvas/scene" {
        params.get("chat").cloned().unwrap_or_default()
    } else if let Some(rest) = path.strip_prefix("/api/canvas/") {
        if rest.is_empty() || rest.contains('/') {
            return text(StatusCode::NOT_FOUND, "not found");
        }
        rest.to_owned()
    } else {
        return text(StatusCode::NOT_FOUND, "not found");
    };

    match *request.method() {
        Method::GET => {
            let if_none_match = request
                .headers()
                .get(header::IF_NONE_MATCH)
                .and_then(|val| val.to_str().ok())
                .map(str::to_owned);
            let canvas = ctx.canvas.clone();

            match tokio::task::spawn_blocking(move || canvas.get_scene(&chat_id)).await {
                Ok(Ok(resp)) => {
                    let mut http_resp = if resp.etag_matches(if_none_match.as_deref()) {
                        (
                            StatusCode::NOT_MODIFIED,
                            [(header::CACHE_CONTROL, "no-store")],
                        )
                            .into_response()
                    } else {
                        json_ok(resp.scene)
                    };

                    if let Ok(etag) = HeaderValue::from_str(&resp.etag) {
                        http_resp.headers_mut().insert(header::ETAG, etag);
                    }

                    http_resp
                }
                Ok(Err(err)) => map_local_view_error(err),
                Err(_) => api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "canvas_unavailable",
                    "Canvas unavailable. Retry.",
                ),
            }
        }
        Method::POST | Method::PUT => {
            let method = request.method().clone();
            if let Err(response) = require_json_mutation(&request, method, "canvas changes") {
                return response;
            }

            let body = match read_json_body(request, CANVAS_BODY_LIMIT).await {
                Ok(value) => value,
                Err(response) => return response,
            };

            let canvas = ctx.canvas.clone();
            let result = tokio::task::spawn_blocking(move || {
                if body.is_null() {
                    canvas.create_chat_scene(&chat_id)
                } else {
                    canvas.save_browser_scene(&chat_id, body)
                }
            })
            .await;

            match result {
                Ok(Ok(scene)) => json_ok(scene),
                Ok(Err(err)) => map_local_view_error(err),
                Err(_) => api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "canvas_unavailable",
                    "Canvas unavailable. Retry.",
                ),
            }
        }
        _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}
