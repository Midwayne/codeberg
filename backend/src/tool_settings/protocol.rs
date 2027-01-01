//! Agent-only Tools operations. Never merge this router into the public web listener.
use super::{ChangeError, Owner, PrivateControls, SettingsError};
use axum::body::Bytes;
use axum::extract::{rejection::BytesRejection, DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type SharedOwner = Arc<Owner<PrivateControls>>;

// The agent parses a 4 KiB browser body and re-encodes it inside the command.
const COMMAND_LIMIT: usize = 32 * 1024;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Command {
    Current {},
    Restore {},
    Environment {},
    Update { change: Value },
}

pub fn private_router(owner: SharedOwner) -> Router {
    Router::new()
        .route("/tools", post(dispatch))
        .layer(DefaultBodyLimit::max(COMMAND_LIMIT))
        .with_state(owner)
}

async fn dispatch(
    State(owner): State<SharedOwner>,
    uri: Uri,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if uri.query().is_some()
        || uri.authority().is_some()
        || headers.contains_key(header::ORIGIN)
        || headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            != Some("application/json")
    {
        return invalid_command();
    }

    let bytes = match body {
        Ok(bytes) => bytes,
        Err(error) => {
            return failure(
                error.status(),
                "invalid_body",
                "Check the Tools request size and retry.",
            )
        }
    };
    let Ok(command) = serde_json::from_slice(&bytes) else {
        return invalid_command();
    };

    let result = match command {
        Command::Current {} => owner.current().await,
        Command::Restore {} => owner.restore().await,
        Command::Update { change } => owner.update(change).await,
        Command::Environment {} => return reply(StatusCode::OK, json!(owner.environment().await)),
    };

    match result {
        Ok(snapshot) => reply(StatusCode::OK, snapshot),
        Err(error) => {
            let (status, code, message) = error.details();
            failure(status, code, message)
        }
    }
}

fn reply(status: StatusCode, value: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(value)).into_response()
}

fn failure(status: StatusCode, code: &str, message: &str) -> Response {
    reply(status, json!({"code":code,"message":message}))
}

fn invalid_command() -> Response {
    failure(
        StatusCode::BAD_REQUEST,
        "invalid_tools_command",
        "Check the private Tools request.",
    )
}

impl SettingsError {
    /// Both HTTP boundaries report the same status and user-facing explanation.
    pub fn details(&self) -> (StatusCode, &'static str, &str) {
        let unavailable = StatusCode::SERVICE_UNAVAILABLE;
        match self {
            SettingsError::Rejected(ChangeError::BadRequest(message)) => {
                (StatusCode::BAD_REQUEST, "invalid_tool_change", message)
            }
            SettingsError::Rejected(ChangeError::InvalidFile(message)) => {
                (unavailable, "invalid_tool_settings", message)
            }
            SettingsError::Changed => (
                StatusCode::CONFLICT,
                "settings_changed",
                "Reload Tools before saving again.",
            ),
            SettingsError::Storage => (
                unavailable,
                "settings_storage",
                "Check storage and reload Tools before retrying.",
            ),
            SettingsError::Interrupted => (
                unavailable,
                "settings_interrupted",
                "Save unconfirmed. Reload Tools before retrying.",
            ),
            SettingsError::CancellationUnconfirmed => (
                unavailable,
                "browser_cleanup_unconfirmed",
                "Browser Use is off. Restart Codeberg to ensure all browser tasks have stopped.",
            ),
        }
    }
}
