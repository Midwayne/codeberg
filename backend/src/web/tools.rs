//! Browser reads must wait on the same owner that accepts private agent changes.
use super::{same_origin, JSON_HEADERS};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::tool_settings::{Owner, PrivateControls};
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Reader(Arc<Owner<PrivateControls>>);

impl Reader {
    pub(super) fn new(owner: Arc<Owner<PrivateControls>>) -> Self {
        Self(owner)
    }

    pub(super) async fn response(&self, headers: &HeaderMap, host: &str) -> Response {
        if !same_origin(headers, host) {
            return (
                StatusCode::FORBIDDEN,
                [(header::CACHE_CONTROL, "no-store")],
                "Cross-origin tool settings are not allowed.",
            )
                .into_response();
        }

        match self.0.current().await {
            Ok(settings) => (JSON_HEADERS, Json(settings)).into_response(),
            Err(error) => {
                let (status, _, message) = error.details();
                (status, JSON_HEADERS, Json(json!({"error":message}))).into_response()
            }
        }
    }
}
