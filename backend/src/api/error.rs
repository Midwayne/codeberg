//! API errors carry a stable machine code and a human-readable recovery hint.
//! The agent forwards `message` to the model and the UI, so keep it actionable.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::borrow::Cow;

#[derive(Debug)]
pub(crate) struct Error {
    status: u16,
    code: &'static str,
    message: Cow<'static, str>,
}

pub(crate) type Result<T> = std::result::Result<T, Error>;

pub(crate) const INVALID: Error = Error::new(400, "INVALID_ARGS", "invalid tool arguments");
pub(crate) const MISSING: Error = Error::new(404, "NOT_FOUND", "not found");
pub(crate) const FORBIDDEN: Error = Error::new(403, "FORBIDDEN", "path escapes repo root");
pub(crate) const INTERNAL: Error = Error::new(500, "INTERNAL", "internal error");
pub(crate) const NOT_READY: Error = Error::new(
    503,
    "NOT_READY",
    "index building; use grep, glob or read_file while indexing and graph creation finish",
);

impl Error {
    pub(crate) const fn new(status: u16, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            code,
            message: Cow::Borrowed(message),
        }
    }

    /// Keep the status and code, replacing the message with specific guidance.
    pub(crate) fn with(mut self, message: impl Into<Cow<'static, str>>) -> Self {
        self.message = message.into();
        self
    }

    pub(super) fn batch_error(&self) -> serde_json::Value {
        json!({"status":self.status,"code":self.code,"message":self.message})
    }

    pub(crate) fn status(&self) -> u16 {
        self.status
    }

    pub(crate) fn code(&self) -> &'static str {
        self.code
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        let base = match error.kind() {
            std::io::ErrorKind::NotFound => MISSING,
            std::io::ErrorKind::PermissionDenied => FORBIDDEN,
            std::io::ErrorKind::TimedOut => Error::new(504, "TIMEOUT", "timeout"),
            _ => Error::new(500, "IO_ERROR", "i/o error"),
        };

        base.with(error.to_string())
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = json!({
            "ok": false,
            "code": self.code,
            "message": self.message,
        });

        (status, Json(body)).into_response()
    }
}
