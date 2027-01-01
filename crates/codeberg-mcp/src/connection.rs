//! Narrow async connection and connector traits for dependency-injected MCP pooling.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::error::McpError;
use crate::types::{McpCallResult, McpServerConfig, McpToolDescriptor};

/// An active session connected to one MCP server.
#[async_trait]
pub trait McpConnection: Send + Sync {
    /// Lists all tools exposed by this server.
    async fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, McpError>;

    /// Invokes one tool by its raw server-local name with cancellation support.
    async fn call_tool(
        &self,
        tool: &str,
        args: Value,
        cancel: CancellationToken,
    ) -> Result<McpCallResult, McpError>;

    /// Gracefully shuts down the underlying transport and any child process.
    async fn close(&self) -> Result<(), McpError>;
}

/// Factory opening [`McpConnection`] instances for configured servers.
#[async_trait]
pub trait McpConnector: Send + Sync {
    /// Connects to the configured server and completes its initialize handshake.
    async fn connect(&self, server: &McpServerConfig) -> Result<Arc<dyn McpConnection>, McpError>;
}
