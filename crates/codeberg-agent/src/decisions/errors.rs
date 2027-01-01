//! Structured errors returned by decision catalog resolution, validation, I/O, or execution.

use thiserror::Error;

/// Error variants emitted across the decision router with stable machine-readable codes.
#[derive(Debug, Error)]
pub enum DecisionError {
    #[error("decision model not found: {0}")]
    ModelNotFound(String),

    #[error("no available decision model configured")]
    ModelUnavailable,

    #[error("invalid decision request: {0}")]
    InvalidRequest(String),

    #[error("invalid decision file: {0}")]
    InvalidFile(String),

    #[error("unable to read decision file {repo}:{path}: {reason}")]
    FileReadFailed {
        repo: String,
        path: String,
        reason: String,
    },

    #[error("decision schema validation failed: {0}")]
    SchemaInvalid(String),

    #[error("invalid decision response: {0}")]
    InvalidResponse(String),

    #[error("invalid decision answer distribution: {0}")]
    InvalidDistribution(String),

    #[error("decision provider error: {0}")]
    Provider(String),

    #[error("decision request timed out")]
    Timeout,

    #[error("decision request cancelled")]
    Cancelled,
}

impl DecisionError {
    /// Stable machine-readable error code surfaced to the model and UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ModelNotFound(_) => "decision_model_not_found",
            Self::ModelUnavailable => "decision_model_unavailable",
            Self::InvalidRequest(_) => "invalid_decision_request",
            Self::InvalidFile(_) => "invalid_decision_file",
            Self::FileReadFailed { .. } => "decision_file_read_failed",
            Self::SchemaInvalid(_) => "decision_schema_invalid",
            Self::InvalidResponse(_) => "invalid_decision_response",
            Self::InvalidDistribution(_) => "invalid_decision_distribution",
            Self::Provider(_) => "decision_provider_error",
            Self::Timeout => "decision_timeout",
            Self::Cancelled => "cancelled",
        }
    }
}
