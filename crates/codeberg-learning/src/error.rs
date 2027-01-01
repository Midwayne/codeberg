//! Error types, stable codes, and HTTP status mapping for Knowledge and Learning.

use codeberg_llm::LlmError;
use thiserror::Error;

/// Errors raised by Knowledge or Learning workflows.
#[derive(Debug, Error)]
pub enum LearningError {
    #[error("storage error: {0}")]
    Storage(String),

    #[error("invalid learning configuration: {0}")]
    Configuration(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    Conflict(String),

    #[error("{0}")]
    InvalidInput(String),

    #[error("{0}")]
    Paused(String),

    #[error("llm error: {0}")]
    Llm(LlmError),

    #[error("operation cancelled")]
    Cancelled,
}

impl From<LlmError> for LearningError {
    fn from(err: LlmError) -> Self {
        match err {
            LlmError::Cancelled => Self::Cancelled,
            other => Self::Llm(other),
        }
    }
}

impl LearningError {
    /// Stable machine-readable error code surfaced to the UI and callers.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Storage(_) => "learning_storage_error",
            Self::Configuration(_) => "learning_config_error",
            Self::NotFound(_) => "learning_not_found",
            Self::Conflict(_) => "learning_conflict",
            Self::InvalidInput(_) => "learning_invalid_input",
            Self::Paused(_) => "learning_paused",
            Self::Llm(err) => err.code(),
            Self::Cancelled => "cancelled",
        }
    }

    /// Corresponding HTTP status code for API route handlers.
    pub fn http_status(&self) -> u16 {
        match self {
            Self::InvalidInput(_) | Self::Configuration(_) => 400,
            Self::NotFound(_) => 404,
            Self::Conflict(_) | Self::Paused(_) => 409,
            Self::Storage(_) | Self::Llm(_) | Self::Cancelled => 500,
        }
    }
}
