use super::{accepts_json, text, JSON_HEADERS};
use axum::body::to_bytes;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::update_bridge::UpdateBridge;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    Status,
    Check,
    Restart,
}

pub(super) enum Action {
    Status,
    Check,
    Restart,
}

#[derive(Clone)]
pub(super) struct BrowserUpdates {
    bridge: Arc<UpdateBridge>,
    access: Access,
}

impl BrowserUpdates {
    pub(super) fn new(bridge: UpdateBridge, access: Access) -> Self {
        Self {
            bridge: Arc::new(bridge),
            access,
        }
    }

    pub(super) fn action(&self, path: &str) -> Option<Action> {
        match path {
            "/api/update" => Some(Action::Status),
            "/api/update/check" if matches!(self.access, Access::Check | Access::Restart) => {
                Some(Action::Check)
            }
            "/api/update/restart" if self.access == Access::Restart => Some(Action::Restart),
            _ => None,
        }
    }

    pub(super) async fn response(
        &self,
        action: Action,
        request: Request,
        same_origin: bool,
    ) -> Response {
        if !same_origin {
            return (
                StatusCode::FORBIDDEN,
                "Cross-origin update requests are not allowed.",
            )
                .into_response();
        }

        let expected = match action {
            Action::Status => Method::GET,
            Action::Check | Action::Restart => Method::POST,
        };
        if request.method() != expected {
            return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        }

        if expected == Method::POST && !accepts_json(request.headers()) {
            return text(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "application/json required",
            );
        }

        let response = match action {
            Action::Status => self.bridge.status().await,
            Action::Check => self.bridge.check().await,
            Action::Restart => {
                let version = match selection(request).await {
                    Ok(value) => value,
                    Err(response) => return response,
                };

                self.bridge.restart(version.as_deref()).await
            }
        };

        let status =
            StatusCode::from_u16(response.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
        (status, JSON_HEADERS, Json(response.body)).into_response()
    }
}

async fn selection(request: Request) -> Result<Option<String>, Response> {
    let bytes = to_bytes(request.into_body(), 4096).await.map_err(|_| {
        rejection(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Restart request exceeds 4 KB. Check for updates and retry.",
        )
    })?;
    if bytes.is_empty() {
        return Ok(None);
    }

    let parsed = serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes));
    if let Ok(Value::Object(mut fields)) = parsed {
        if fields.is_empty() {
            return Ok(None);
        }

        if let Some(Value::String(version)) = fields.remove("version") {
            return Ok(Some(version));
        }
    }

    Err(rejection(
        StatusCode::BAD_REQUEST,
        "Invalid restart request. Check for updates and retry.",
    ))
}

fn rejection(status: StatusCode, message: &str) -> Response {
    (status, JSON_HEADERS, Json(json!({"error":message}))).into_response()
}
