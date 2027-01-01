//! Native standalone tool settings and unmanaged update route handlers.
use super::http_util::{json_ok, json_status, require_same_origin};
use crate::web::{accepts_json, text, update::BrowserUpdates, JSON_HEADERS};
use axum::body::to_bytes;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::managed_search::{Operation, PublicStatus, SearchBridge};
use codeberg_d::tool_settings::{Controls, Owner, SettingsError};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

const TOOL_BODY_LIMIT: usize = 4096;

/// Tool controls adapter for standalone mode without a legacy Node `c.sock`.
pub(crate) struct StandaloneControls {
    search: Option<SearchBridge>,
}

impl StandaloneControls {
    pub(crate) fn new(search: Option<SearchBridge>) -> Self {
        Self { search }
    }
}

impl Controls for StandaloneControls {
    async fn cancel_browsers(&self) -> Result<(), SettingsError> {
        Ok(())
    }

    async fn search(&self, operation: Operation) -> Option<PublicStatus> {
        Some(self.search.as_ref()?.request(operation).await)
    }
}

#[derive(Clone)]
pub(crate) struct StandaloneTools {
    owner: Arc<Owner<StandaloneControls>>,
}

impl StandaloneTools {
    pub(crate) fn new(home: &Path, search: Option<SearchBridge>) -> Self {
        let controls = Arc::new(StandaloneControls::new(search));
        let owner = Arc::new(Owner::new(home, controls));

        Self { owner }
    }

    pub(crate) async fn handle(&self, request: Request) -> Response {
        if let Err(response) = require_same_origin(request.headers(), "tool settings") {
            return response;
        }

        let result = match *request.method() {
            Method::GET => self.owner.current().await,
            Method::PUT => {
                let change = match parse_tool_change(request).await {
                    Ok(value) => value,
                    Err(response) => return response,
                };

                self.owner.update(change).await
            }
            _ => return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
        };

        match result {
            Ok(settings) => (JSON_HEADERS, Json(settings)).into_response(),
            Err(error) => {
                let (status, _, message) = error.details();
                json_status(status, json!({ "error": message }))
            }
        }
    }
}

pub(crate) async fn handle_update(
    updates: Option<&BrowserUpdates>,
    request: Request,
    host: &str,
) -> Response {
    let path = request.uri().path();

    if let Some(bridge) = updates {
        if let Some(action) = bridge.action(path) {
            let allowed = crate::web::same_origin(request.headers(), host);
            return bridge.response(action, request, allowed).await;
        }
    }

    if !crate::web::same_origin(request.headers(), host) {
        return text(
            StatusCode::FORBIDDEN,
            "Cross-origin update requests are not allowed.",
        );
    }

    let expected = if path == "/api/update" {
        Method::GET
    } else {
        Method::POST
    };
    if *request.method() != expected {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    if expected == Method::POST && !accepts_json(request.headers()) {
        return text(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "application/json required",
        );
    }

    json_ok(json!({
        "state": "unsupported",
        "current": "",
        "automatic": false,
        "message": "Start Codeberg with the codeberg command to get updates in the app.",
    }))
}

async fn parse_tool_change(request: Request) -> Result<Value, Response> {
    if !accepts_json(request.headers()) {
        return Err(text(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "application/json required",
        ));
    }

    let bytes = to_bytes(request.into_body(), TOOL_BODY_LIMIT)
        .await
        .map_err(|_| {
            json_status(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({ "error": "Tool settings request exceeds 4 KB." }),
            )
        })?;

    serde_json::from_str(&String::from_utf8_lossy(&bytes)).map_err(|_| {
        json_status(
            StatusCode::BAD_REQUEST,
            json!({ "error": "Malformed tool settings JSON." }),
        )
    })
}
