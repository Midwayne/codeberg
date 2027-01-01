//! Shared HTTP validation, JSON extraction, query parsing, and error mapping.
use crate::web::{accepts_json, error, same_origin, text, valid_connection, JSON_HEADERS};
use axum::body::to_bytes;
use axum::extract::Request;
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::local_views::LocalViewError;
use codeberg_d::run_manager::RunError;
use codeberg_d::schedules::ScheduleError;
use codeberg_d::session_store::SessionError;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use url::form_urlencoded;

pub(crate) const DEFAULT_BODY_LIMIT: usize = 2 * 1024 * 1024;
pub(crate) const CHAT_BODY_LIMIT: usize = 32 * 1024 * 1024;
pub(crate) const CANVAS_BODY_LIMIT: usize = 20 * 1024 * 1024;

pub(crate) fn validate_browser_request(hosts: &[String; 2], request: &Request) -> Option<Response> {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());

    if !hosts.iter().any(|name| Some(name.as_str()) == host)
        || headers.get_all(header::HOST).iter().count() != 1
        || request.uri().authority().is_some()
        || request.method() == Method::CONNECT
        || headers.contains_key(header::UPGRADE)
        || !valid_connection(headers)
    {
        return Some(error(
            StatusCode::BAD_REQUEST,
            "invalid_web_request",
            "Open the local Codeberg URL in your browser.",
        ));
    }

    None
}

pub(crate) fn request_host(headers: &HeaderMap) -> &str {
    headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

pub(crate) fn require_same_origin(headers: &HeaderMap, action: &str) -> Result<(), Response> {
    if !same_origin(headers, request_host(headers)) {
        return Err(text(
            StatusCode::FORBIDDEN,
            &format!("cross-origin {action} are not allowed"),
        ));
    }

    Ok(())
}

pub(crate) fn require_json_mutation(
    request: &Request,
    expected: Method,
    action: &str,
) -> Result<(), Response> {
    if *request.method() != expected {
        return Err(text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"));
    }

    require_same_origin(request.headers(), action)?;

    if !accepts_json(request.headers()) {
        return Err(text(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "application/json required",
        ));
    }

    Ok(())
}

pub(crate) async fn read_json_body(request: Request, limit: usize) -> Result<Value, Response> {
    let bytes = to_bytes(request.into_body(), limit)
        .await
        .map_err(|_| text(StatusCode::PAYLOAD_TOO_LARGE, "Request body is too large."))?;

    if bytes.is_empty() {
        return Ok(Value::Null);
    }

    serde_json::from_slice(&bytes)
        .map_err(|_| text(StatusCode::BAD_REQUEST, "Invalid JSON request body."))
}

pub(crate) fn query_params(uri: &Uri) -> HashMap<String, String> {
    let Some(query) = uri.query() else {
        return HashMap::new();
    };

    form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect()
}

pub(crate) fn json_ok<T: Serialize>(value: T) -> Response {
    (StatusCode::OK, JSON_HEADERS, Json(value)).into_response()
}

pub(crate) fn json_status<T: Serialize>(status: StatusCode, value: T) -> Response {
    (status, JSON_HEADERS, Json(value)).into_response()
}

pub(crate) fn no_content() -> Response {
    (
        StatusCode::NO_CONTENT,
        [(header::CACHE_CONTROL, "no-store")],
    )
        .into_response()
}

pub(crate) fn api_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        JSON_HEADERS,
        Json(json!({ "code": code, "message": message })),
    )
        .into_response()
}

pub(crate) fn map_session_error(err: SessionError) -> Response {
    let code = err.code();
    match err {
        SessionError::InvalidId(msg)
        | SessionError::InvalidMessageId(msg)
        | SessionError::InvalidTitle(msg) => text(StatusCode::BAD_REQUEST, &msg),
        SessionError::Busy(msg) | SessionError::Conflict(msg) => text(StatusCode::CONFLICT, &msg),
        SessionError::MixedStore(msg) | SessionError::Symlink(msg) => {
            api_error(StatusCode::CONFLICT, code, &msg)
        }
        SessionError::Corrupt(msg) => api_error(StatusCode::INTERNAL_SERVER_ERROR, code, &msg),
        SessionError::Json(err) => {
            api_error(StatusCode::INTERNAL_SERVER_ERROR, code, &err.to_string())
        }
        SessionError::Io(err) => {
            api_error(StatusCode::INTERNAL_SERVER_ERROR, code, &err.to_string())
        }
        SessionError::Sqlite(err) => {
            api_error(StatusCode::INTERNAL_SERVER_ERROR, code, &err.to_string())
        }
    }
}

pub(crate) fn map_run_error(err: RunError) -> Response {
    let status = StatusCode::from_u16(err.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    text(status, &err.message)
}

pub(crate) fn map_schedule_error(err: ScheduleError) -> Response {
    let status = StatusCode::from_u16(err.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    text(status, &err.to_string())
}

pub(crate) fn map_local_view_error(err: LocalViewError) -> Response {
    let status = StatusCode::from_u16(err.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
    json_status(status, json!({ "error": err.message, "code": err.code }))
}

/// Extracts `X-Codeberg-Project`, rejecting duplicate headers with 400.
pub(crate) fn selected_project_header(
    headers: &HeaderMap,
    uri: &Uri,
    allow_query_fallback: bool,
) -> Result<Option<String>, Response> {
    let count = headers.get_all("x-codeberg-project").iter().count();
    if count > 1 {
        return Err(text(StatusCode::BAD_REQUEST, "invalid project selection"));
    }

    if let Some(value) = headers.get("x-codeberg-project") {
        let id = value
            .to_str()
            .map_err(|_| text(StatusCode::BAD_REQUEST, "invalid project selection"))?;

        return Ok(Some(id.to_owned()));
    }

    if allow_query_fallback {
        let params = query_params(uri);
        if let Some(project) = params.get("project").filter(|value| !value.is_empty()) {
            return Ok(Some(project.clone()));
        }
    }

    Ok(None)
}
