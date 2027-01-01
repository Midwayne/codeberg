//! LLM provider abstraction backed by the OSS `genai` crate, offline `DemoProvider`,
//! and unified `models.yml` catalog resolution.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable error codes returned by LLM provider operations.
#[derive(Debug, Error)]
pub enum LlmError {
    #[error("provider configuration error: {0}")]
    Configuration(String),

    #[error("provider request failed: {0}")]
    Provider(String),

    #[error("request cancelled")]
    Cancelled,
}

impl From<genai::Error> for LlmError {
    fn from(error: genai::Error) -> Self {
        Self::Provider(error.to_string())
    }
}

/// Token usage accounting returned for a model call or step.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

/// Normalized stop reason matching AI SDK UI Message Stream v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FinishReason {
    Stop,
    Length,
    ToolCalls,
    ContentFilter,
    Error,
    Other,
}

/// Builds a default `genai::Client` for upstream provider calls.
pub fn default_genai_client() -> Result<genai::Client, LlmError> {
    genai::Client::new().map_err(LlmError::from)
}
