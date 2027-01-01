//! Read-only local views, extensions, canvas, themes, learning, and metadata services.
//!
//! Serves browser pages, settings panels, and read-only dashboards directly in Rust
//! without starting an external Node worker process.

pub mod canvas;
pub mod extensions;
mod io;
mod io_write;
pub mod learning;
pub mod metadata;
mod redact;
pub mod themes;

use std::fmt;

pub use io::{
    is_valid_session_id, open_dir_nofollow, open_regular_nofollow, open_sub_dir_nofollow,
    read_bounded_file, read_bounded_in, read_json_bounded, read_json_in, validate_safe_segment,
    CANVAS_JSON_LIMIT, DEFAULT_JSON_LIMIT, SKILL_FILE_LIMIT,
};
pub use io_write::{now_iso8601, write_bytes_atomic};
pub use redact::{redact_secrets, redact_str};

/// Structured error with HTTP status, stable code, and user-actionable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalViewError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

impl LocalViewError {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, "invalid_request", message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(403, "forbidden", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(404, "not_found", message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(409, "conflict", message)
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(503, "unavailable", message)
    }

    pub fn cancelled() -> Self {
        Self::new(499, "cancelled", "Request was cancelled.")
    }
}

impl fmt::Display for LocalViewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.code, self.status, self.message)
    }
}

impl std::error::Error for LocalViewError {}

pub type LocalViewResult<T> = Result<T, LocalViewError>;
