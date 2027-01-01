//! Native Rust agent runtime: UI Message Stream v1, context engine, request budgeting, worklist, and prompt hooks.

pub mod agent;
pub mod budget;
pub mod context;
pub mod decisions;
pub mod hooks;
pub mod proactive;
pub mod prompts;
pub mod stream_v1;
pub mod subagents;
pub mod tasks;
pub mod worklist;

pub mod tools;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub use budget::{RequestCheckpoint, RequestCheckpoints};
pub use context::publish_skills;
pub use tools::{
    CodeSearchBackend, CodeSearchCatalog, CodeSearchError, CodeSearchResult, ToolCallContext,
    ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec,
};

/// Errors returned by agent execution, stream encoding, or core runtime modules.
#[derive(Debug, Error)]
pub enum AgentError {
    #[error("invalid stream chunk: {0}")]
    InvalidStreamChunk(String),

    #[error("context error: {0}")]
    Context(#[from] context::ContextError),

    #[error("budget error: {0}")]
    Budget(#[from] budget::BudgetError),

    #[error("worklist error: {0}")]
    Worklist(#[from] worklist::WorklistError),

    #[error("llm error: {0}")]
    Llm(#[from] codeberg_llm::LlmError),

    #[error("mcp error: {0}")]
    Mcp(#[from] codeberg_mcp::McpError),

    #[error("agent execution cancelled")]
    Cancelled,
}

impl AgentError {
    /// Stable machine-readable error code surfaced to the model and UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidStreamChunk(_) => "invalid_stream_chunk",
            Self::Context(err) => err.code(),
            Self::Budget(err) => err.code(),
            Self::Worklist(err) => err.code(),
            Self::Llm(err) => err.code(),
            Self::Mcp(err) => err.code(),
            Self::Cancelled => "cancelled",
        }
    }
}

/// Minimal envelope used to validate captured UI Message Stream v1 wire chunks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamChunkEnvelope {
    #[serde(rename = "type")]
    pub kind: String,

    #[serde(flatten)]
    pub fields: serde_json::Map<String, Value>,
}
