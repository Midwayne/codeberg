//! Narrow in-process interface decoupling `codeberg-agent` codebase tools from `codeberg-d`.

use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::tools::core::ToolSpec;

/// Structured error returned by a `CodeSearchBackend` operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSearchError {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl CodeSearchError {
    /// Creates a new structured backend error.
    pub fn new(status: u16, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for CodeSearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for CodeSearchError {}

/// Tool catalog advertised by a codebase search backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSearchCatalog {
    pub tools: Vec<ToolSpec>,
    pub batch_names: Vec<String>,
    pub spill_names: Vec<String>,
}

/// Result of a single codebase tool call, distinguishing spilled payloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CodeSearchResult {
    Value(Value),
    Spill(Value),
}

/// In-process (or mocked) backend implementing Codeberg's indexed source and graph tools.
#[async_trait]
pub trait CodeSearchBackend: Send + Sync {
    /// Returns available tool schemas plus batchable and spillable tool names.
    async fn list_tools(&self) -> Result<CodeSearchCatalog, CodeSearchError>;

    /// Returns backend readiness and repository root metadata.
    async fn health(&self) -> Result<Value, CodeSearchError>;

    /// Executes a single named codebase tool call, honoring cancellation.
    async fn call_tool(
        &self,
        name: &str,
        args: Value,
        cancel: CancellationToken,
    ) -> Result<CodeSearchResult, CodeSearchError>;

    /// Executes a batch of read-only lookup calls against one consistent index snapshot.
    async fn call_batch(
        &self,
        calls: Vec<(String, Value)>,
        cancel: CancellationToken,
    ) -> Result<Vec<Result<Value, CodeSearchError>>, CodeSearchError>;
}
