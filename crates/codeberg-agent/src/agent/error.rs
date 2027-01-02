//! Structured errors for the multi-step agent loop.

use thiserror::Error;

use crate::budget::BudgetError;
use crate::context::ContextError;

/// Errors returned by `AgentLoop`, liveness watchdogs, compaction, and history summarization.
#[derive(Debug, Error)]
pub enum AgentLoopError {
    #[error("llm error: {0}")]
    Llm(#[from] codeberg_llm::LlmError),

    #[error("budget error: {0}")]
    Budget(#[from] BudgetError),

    #[error("context error: {0}")]
    Context(#[from] ContextError),

    #[error("Model request timed out after {request_ms} ms with no response.")]
    RequestTimeout { request_ms: u64 },

    #[error("Model stream stalled after {idle_ms} ms with no output.")]
    Stalled { idle_ms: u64 },

    #[error("Model stream ended without producing output.")]
    EmptyStream,

    #[error("History summary was empty or incomplete.")]
    IncompleteSummary,

    #[error("Agent execution cancelled.")]
    Cancelled,
}

impl AgentLoopError {
    /// Stable machine-readable error code surfaced to callers and UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Llm(err) => err.code(),
            Self::Budget(err) => err.code(),
            Self::Context(err) => err.code(),
            Self::RequestTimeout { .. } => "model_request_timeout",
            Self::Stalled { .. } => "model_stream_stalled",
            Self::EmptyStream => "model_empty_stream",
            Self::IncompleteSummary => "incomplete_summary",
            Self::Cancelled => "cancelled",
        }
    }

    /// Returns `true` when the error represents a context-window overflow from a provider or budgeter.
    pub fn is_context_overflow(&self) -> bool {
        match self {
            Self::Budget(BudgetError::ContextExceeded) => true,
            Self::Llm(err) => {
                let lower = err.to_string().to_ascii_lowercase();
                lower.contains("context length")
                    || lower.contains("context window")
                    || lower.contains("maximum context")
                    || lower.contains("prompt is too long")
                    || lower.contains("too many tokens")
            }
            Self::Budget(BudgetError::Context(_))
            | Self::Context(_)
            | Self::RequestTimeout { .. }
            | Self::Stalled { .. }
            | Self::EmptyStream
            | Self::IncompleteSummary
            | Self::Cancelled => false,
        }
    }
}
