//! Native Rust agent runtime: UI Message Stream v1, multi-step loop, context engine, and tools.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Errors returned by agent execution or stream encoding.
#[derive(Debug, Error)]
pub enum AgentError {
    #[error("invalid stream chunk: {0}")]
    InvalidStreamChunk(String),

    #[error("agent execution cancelled")]
    Cancelled,
}

/// Minimal envelope used to validate captured UI Message Stream v1 wire chunks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamChunkEnvelope {
    #[serde(rename = "type")]
    pub kind: String,

    #[serde(flatten)]
    pub fields: serde_json::Map<String, Value>,
}
