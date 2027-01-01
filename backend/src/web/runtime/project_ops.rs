//! Project folder picker, config open, health status, retry, and citation endpoints.
use super::http_util::{
    api_error, json_ok, json_status, query_params, read_json_body, require_json_mutation,
    require_same_origin, DEFAULT_BODY_LIMIT,
};
use super::hub::RuntimeHub;
use crate::web::{text, JSON_HEADERS};
use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;
use tower::ServiceExt;

const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
const STATUS_TIMEOUT: Duration = Duration::from_secs(15);
const PICKER_TIMEOUT: Duration = Duration::from_secs(310);

pub(crate) async fn handle_pick_directory(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "folder selection") {
        return response;
    }

    let body = match read_json_body(request, 8192).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    let Ok(req) = Request::builder()
        .method("POST")
        .uri("/projects/pick-directory")
        .header("content-type", "application/json")
        .body(Body::from(bytes))
    else {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "picker_request_failed",
            "Could not build folder picker request.",
        );
    };

    let resp = match timeout(PICKER_TIMEOUT, hub.daemon_app.clone().oneshot(req)).await {
        Ok(Ok(response)) => response,
        Err(_) => {
            return api_error(
                StatusCode::REQUEST_TIMEOUT,
                "picker_timeout",
                "Folder selection timed out.",
            );
        }
    };

    forward_json_response(resp).await
}

pub(crate) async fn handle_open_config(hub: &Arc<RuntimeHub>, request: Request) -> Response {
    if let Err(response) = require_json_mutation(&request, Method::POST, "config actions") {
        return response;
    }

    let path = std::path::absolute(&hub.home).unwrap_or_else(|_| hub.home.clone());
    let path_str = path.to_string_lossy().into_owned();

    let created = fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&path);

    if created.is_err() {
        return json_status(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "path": path_str,
                "message": "Could not open the system file manager. Open this config directory manually.",
            }),
        );
    }

    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };

    let outcome = timeout(
        Duration::from_secs(10),
        Command::new(program).arg(&path).kill_on_drop(true).output(),
    )
    .await;

    match outcome {
        Ok(Ok(output)) if output.status.success() => json_ok(json!({ "path": path_str })),
        _ => json_status(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "path": path_str,
                "message": "Could not open the system file manager. Open this config directory manually.",
            }),
        ),
    }
}

pub(crate) async fn handle_project_status(
    hub: &Arc<RuntimeHub>,
    request: Request,
    project_id: &str,
) -> Response {
    const BUSY: &str = "Project service did not respond in time. Codeberg may be busy indexing. Try again shortly.";

    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let health = hub.registry.health(Some(project_id));
    let response = match timeout(STATUS_TIMEOUT, health).await {
        Ok(Some(response)) => response,
        Ok(None) => {
            return text(
                StatusCode::SERVICE_UNAVAILABLE,
                "Project service unavailable",
            )
        }
        Err(_) => return text(StatusCode::GATEWAY_TIMEOUT, BUSY),
    };

    if response.status().is_success() {
        return (JSON_HEADERS, response).into_response();
    }

    let status = if response.status().is_server_error() {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        response.status()
    };

    let bytes = to_bytes(response.into_body(), 65536)
        .await
        .unwrap_or_default();
    let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let message = parsed["message"]
        .as_str()
        .unwrap_or("Project service unavailable");

    text(status, message)
}

pub(crate) async fn handle_project_retry(
    hub: &Arc<RuntimeHub>,
    request: Request,
    project_id: &str,
) -> Response {
    if *request.method() != Method::POST {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    if let Err(response) = require_same_origin(request.headers(), "project changes") {
        return response;
    }

    let Ok(req) = Request::builder()
        .method("POST")
        .uri(format!("/projects/{project_id}/retry"))
        .body(Body::empty())
    else {
        return api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "retry_failed",
            "Could not build retry request.",
        );
    };

    let Ok(resp) = hub.daemon_app.clone().oneshot(req).await;
    forward_json_response(resp).await
}

pub(crate) async fn handle_source(
    hub: &Arc<RuntimeHub>,
    request: Request,
    project_id: &str,
) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let params = query_params(request.uri());
    let path = params.get("path").map(String::as_str).unwrap_or("").trim();
    if path.is_empty() {
        return text(StatusCode::BAD_REQUEST, "path is required");
    }

    let line = match params.get("line") {
        None => 1usize,
        Some(raw) => match raw.parse::<usize>() {
            Ok(n) if n > 0 && (n as u64) <= MAX_SAFE_INTEGER => n,
            _ => return text(StatusCode::BAD_REQUEST, "invalid line number"),
        },
    };

    match timeout(
        STATUS_TIMEOUT,
        hub.registry.citation(Some(project_id), path, line),
    )
    .await
    {
        Ok(Ok(Some(source))) => json_ok(source),
        Ok(Ok(None)) => text(StatusCode::NOT_FOUND, "source file not found"),
        Ok(Err(err)) => text(StatusCode::BAD_REQUEST, &err.to_string()),
        Err(_) => text(
            StatusCode::GATEWAY_TIMEOUT,
            "Reading this file took too long.",
        ),
    }
}

async fn forward_json_response(resp: Response) -> Response {
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), DEFAULT_BODY_LIMIT)
        .await
        .unwrap_or_default();
    let parsed: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));

    json_status(status, parsed)
}
