//! Model Context Protocol (MCP) client and server pooling powered by the official `rmcp` SDK.

use rmcp::model::Tool as RmcpTool;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Errors raised when connecting to or invoking an MCP server.
#[derive(Debug, Error)]
pub enum McpError {
    #[error("invalid MCP configuration: {0}")]
    Configuration(String),

    #[error("MCP transport error: {0}")]
    Transport(String),

    #[error("MCP protocol error: {0}")]
    Protocol(String),

    #[error("MCP operation timed out")]
    Timeout,

    #[error("MCP operation cancelled")]
    Cancelled,
}

/// Normalized descriptor for a tool discovered from an MCP server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDescriptor {
    pub server: String,
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Value,
}

impl McpToolDescriptor {
    /// Converts an `rmcp` protocol tool definition into Codeberg's descriptor.
    pub fn from_rmcp(server: impl Into<String>, tool: &RmcpTool) -> Self {
        let input_schema = serde_json::to_value(&tool.input_schema)
            .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));

        Self {
            server: server.into(),
            name: tool.name.to_string(),
            description: tool.description.as_ref().map(ToString::to_string),
            input_schema,
        }
    }
}
