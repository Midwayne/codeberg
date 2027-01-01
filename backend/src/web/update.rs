use super::{accepts_json, same_origin, text, JSON_HEADERS};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::update_bridge::UpdateBridge;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    Status,
    Check,
}

pub(super) enum Action {
    Status,
    Check,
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
            "/api/update/check" if self.access == Access::Check => Some(Action::Check),
            _ => None,
        }
    }

    pub(super) async fn response(
        &self,
        action: Action,
        method: &Method,
        headers: &HeaderMap,
        host: &str,
    ) -> Response {
        if !same_origin(headers, host) {
            return (
                StatusCode::FORBIDDEN,
                "Cross-origin update requests are not allowed.",
            )
                .into_response();
        }

        let expected = match action {
            Action::Status => Method::GET,
            Action::Check => Method::POST,
        };
        if method != expected {
            return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        }

        let response = match action {
            Action::Status => self.bridge.status().await,
            Action::Check => {
                if !accepts_json(headers) {
                    return text(
                        StatusCode::UNSUPPORTED_MEDIA_TYPE,
                        "application/json required",
                    );
                }

                self.bridge.check().await
            }
        };

        let status =
            StatusCode::from_u16(response.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
        (status, JSON_HEADERS, Json(response.body)).into_response()
    }
}
