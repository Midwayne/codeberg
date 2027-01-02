//! Core configuration and lifecycle status types for MCP.

use std::collections::BTreeMap;
use std::fmt;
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
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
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

impl fmt::Debug for McpTransportConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stdio {
                command,
                args,
                env,
                cwd,
            } => {
                let env_keys: Vec<&str> = env.keys().map(String::as_str).collect();
                f.debug_struct("Stdio")
                    .field("command", command)
                    .field("args", args)
                    .field("env_keys", &env_keys)
                    .field("cwd", cwd)
                    .finish()
            }
            Self::StreamableHttp { url, headers } => {
                let header_keys: Vec<&str> = headers.keys().map(String::as_str).collect();
                f.debug_struct("StreamableHttp")
                    .field("url", url)
                    .field("header_keys", &header_keys)
                    .finish()
            }
            Self::Sse { url, headers } => {
                let header_keys: Vec<&str> = headers.keys().map(String::as_str).collect();
                f.debug_struct("Sse")
                    .field("url", url)
                    .field("header_keys", &header_keys)
                    .finish()
            }
        }
    }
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
#[derive(Clone)]
pub struct McpInterpolateContext {
    pub env: BTreeMap<String, String>,
    pub workspace_folder: PathBuf,
    pub user_home: PathBuf,
}

impl fmt::Debug for McpInterpolateContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let env_keys: Vec<&str> = self.env.keys().map(String::as_str).collect();
        f.debug_struct("McpInterpolateContext")
            .field("env_keys", &env_keys)
            .field("workspace_folder", &self.workspace_folder)
            .field("user_home", &self.user_home)
            .finish()
    }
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
