//! Structured errors for canvas validation, storage, locking, and optimistic concurrency.

use thiserror::Error;

/// Errors returned by canvas mutations, validation, and disk persistence.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CanvasError {
    #[error("{0}")]
    InvalidRequest(String),

    #[error("{0}")]
    Forbidden(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    Conflict(String),

    #[error("Canvas revision conflict: expected {expected_revision}, current {current_revision}. Read canvas_get and retry.")]
    RevisionConflict {
        expected_revision: u64,
        current_revision: u64,
    },

    #[error("{0}")]
    Unavailable(String),
}

impl CanvasError {
    /// Stable machine-readable error code for tool results and HTTP responses.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidRequest(_) => "invalid_request",
            Self::Forbidden(_) => "forbidden",
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "conflict",
            Self::RevisionConflict { .. } => "CANVAS_REVISION_CONFLICT",
            Self::Unavailable(_) => "unavailable",
        }
    }

    /// Matching HTTP status code parity with `backend/src/local_views/canvas`.
    pub fn status(&self) -> u16 {
        match self {
            Self::InvalidRequest(_) => 400,
            Self::Forbidden(_) => 403,
            Self::NotFound(_) => 404,
            Self::Conflict(_) | Self::RevisionConflict { .. } => 409,
            Self::Unavailable(_) => 503,
        }
    }
}

pub type CanvasResult<T> = Result<T, CanvasError>;
