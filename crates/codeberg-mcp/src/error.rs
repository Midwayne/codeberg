//! Error types with stable codes and actionable messages for MCP operations.

use thiserror::Error;

/// Errors raised when loading MCP configuration, connecting to servers, or invoking tools.
#[derive(Debug, Error)]
pub enum McpError {
    #[error("invalid MCP configuration: {0}")]
    Configuration(String),

    #[error("unsupported MCP transport '{kind}' for server '{server}': {message}")]
    UnsupportedTransport {
        server: String,
        kind: String,
        message: String,
    },

    #[error("MCP transport error: {0}")]
    Transport(String),

    #[error("MCP protocol error: {0}")]
    Protocol(String),

    #[error("MCP server '{0}' is not connected or configured")]
    ServerNotFound(String),

    #[error("MCP tool '{0}' is not available")]
    ToolNotFound(String),

    #[error("MCP operation timed out")]
    Timeout,

    #[error("MCP operation cancelled")]
    Cancelled,
}

impl McpError {
    /// Stable machine-readable error code returned to callers and UI layers.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Configuration(_) => "invalid_mcp_configuration",
            Self::UnsupportedTransport { .. } => "unsupported_mcp_transport",
            Self::Transport(_) => "mcp_transport_error",
            Self::Protocol(_) => "mcp_protocol_error",
            Self::ServerNotFound(_) => "mcp_server_not_found",
            Self::ToolNotFound(_) => "mcp_tool_not_found",
            Self::Timeout => "mcp_timeout",
            Self::Cancelled => "mcp_cancelled",
        }
    }
}
