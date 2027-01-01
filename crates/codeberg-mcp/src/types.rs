//! Core configuration and lifecycle status types for MCP.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use crate::tool_types::{McpCallResult, McpToolDescriptor, NamespacedMcpTool};

/// Default timeout for MCP initialize handshakes and tool calls (15 seconds).
pub const DEFAULT_INIT_TIMEOUT_MS: u64 = 15_000;

/// Transport protocol family for an MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpTransportKind {
    Stdio,
    Http,
    Sse,
}

impl McpTransportKind {
    /// Stable lowercase transport label used in reports and error messages.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::Http => "http",
            Self::Sse => "sse",
        }
    }
}

/// Transport-specific connection settings for an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum McpTransportConfig {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<PathBuf>,
    },
    StreamableHttp {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
    Sse {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
}

impl McpTransportConfig {
    /// Returns the transport protocol kind for this configuration.
    pub fn kind(&self) -> McpTransportKind {
        match self {
            Self::Stdio { .. } => McpTransportKind::Stdio,
            Self::StreamableHttp { .. } => McpTransportKind::Http,
            Self::Sse { .. } => McpTransportKind::Sse,
        }
    }
}

/// Normalized configuration for one MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub name: String,
    pub transport: McpTransportConfig,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl McpServerConfig {
    /// Returns the configured timeout or the 15-second default.
    pub fn timeout(&self) -> Duration {
        let ms = self
            .timeout_ms
            .filter(|&v| v > 0)
            .unwrap_or(DEFAULT_INIT_TIMEOUT_MS);

        Duration::from_millis(ms)
    }

    /// Returns the transport protocol kind for this server.
    pub fn kind(&self) -> McpTransportKind {
        self.transport.kind()
    }
}

/// Fully resolved MCP configuration after file discovery, merging, and fingerprinting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConfig {
    pub enabled: bool,
    pub servers: Vec<McpServerConfig>,
    pub disabled_servers: Vec<McpServerConfig>,
    pub files: Vec<PathBuf>,
    pub sources: BTreeMap<String, PathBuf>,
    pub warnings: Vec<String>,
    pub fingerprint: String,
}

/// Context for `${env:VAR}`, `${workspaceFolder}`, and `${userHome}` interpolation.
#[derive(Debug, Clone)]
pub struct McpInterpolateContext {
    pub env: BTreeMap<String, String>,
    pub workspace_folder: PathBuf,
    pub user_home: PathBuf,
}

/// Connection lifecycle status for one configured MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum McpServerStatus {
    Connected { tool_count: usize },
    Unavailable { error: String },
    Disabled,
    Closed,
}

/// Status report emitted by `McpPool` for a server in a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerReport {
    pub name: String,
    pub transport: McpTransportKind,
    pub status: McpServerStatus,
}
