//! Browser operations share the same settings owner as private agent commands.
use super::JSON_HEADERS;
use axum::body::to_bytes;
use axum::extract::Request;
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_d::tool_settings::{Owner, PrivateControls};
use serde_json::{json, Value};
use std::sync::Arc;

const LIMIT: usize = 4096;

#[derive(Clone)]
pub(super) struct BrowserTools {
    owner: Arc<Owner<PrivateControls>>,
    mutations: bool,
}

impl BrowserTools {
    pub(super) fn new(owner: Arc<Owner<PrivateControls>>, mutations: bool) -> Self {
        Self { owner, mutations }
    }

    pub(super) fn accepts(&self, method: &Method) -> bool {
        method == Method::GET || (self.mutations && method == Method::PUT)
    }

    pub(super) async fn response(&self, request: Request, same_origin: bool) -> Response {
        if !same_origin {
            return text(
                StatusCode::FORBIDDEN,
                "Cross-origin tool settings are not allowed.",
            );
        }

        let result = if request.method() == Method::GET {
            self.owner.current().await
        } else {
            let change = match parse_change(request).await {
                Ok(value) => value,
                Err(response) => return response,
            };
            self.owner.update(change).await
        };

        match result {
            Ok(settings) => (JSON_HEADERS, Json(settings)).into_response(),
            Err(error) => {
                let (status, _, message) = error.details();
                rejected(status, message)
            }
        }
    }
}

async fn parse_change(request: Request) -> Result<Value, Response> {
    let content = request.headers().get(header::CONTENT_TYPE);
    if !content.is_some_and(|value| value.as_bytes().starts_with(b"application/json")) {
        return Err(text(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "application/json required",
        ));
    }

    let bytes = to_bytes(request.into_body(), LIMIT).await.map_err(|_| {
        rejected(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Tool settings request exceeds 4 KB.",
        )
    })?;

    // The agent decodes UTF-8 with replacement before parsing JSON.
    serde_json::from_str(&String::from_utf8_lossy(&bytes))
        .map_err(|_| rejected(StatusCode::BAD_REQUEST, "Malformed tool settings JSON."))
}

fn text(status: StatusCode, message: &'static str) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], message).into_response()
}

fn rejected(status: StatusCode, message: &str) -> Response {
    (status, JSON_HEADERS, Json(json!({"error":message}))).into_response()
}
