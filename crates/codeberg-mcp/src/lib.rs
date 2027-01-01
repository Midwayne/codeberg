//! Model Context Protocol (MCP) client and server pooling powered by the official `rmcp` SDK.

pub mod builtin;
pub mod config;
mod config_discover;
mod config_env;
pub mod config_parse;
mod config_server;
mod config_values;
pub mod connection;
pub mod error;
pub mod names;
pub mod pool;
mod pool_entry;
pub mod rmcp_client;
mod rmcp_transport;
mod tool_types;
pub mod types;

pub use builtin::{
    builtin_database_server, find_builtin_dbmcp_binary, BuiltinDatabaseOptions,
    BuiltinDatabaseResult, DBMCP_SERVER_NAME,
};
pub use config::{
    compute_fingerprint, discover_mcp_config_paths, find_git_root, indexed_roots_from_env,
    mcp_config_from_env, McpConfigIo,
};
pub use config_parse::{parse_mcp_json, ParseMcpJsonOptions, ParsedMcpJson};
pub use config_values::interpolate_mcp_string;
pub use connection::{McpConnection, McpConnector};
pub use error::McpError;
pub use names::{assign_namespaced_tools, is_deferred_mcp_tool, mcp_tool_name, MAX_TOOL_NAME};
pub use pool::McpPool;
pub use rmcp_client::{RmcpClient, RmcpConnector};
pub use types::{
    McpCallResult, McpConfig, McpInterpolateContext, McpServerConfig, McpServerReport,
    McpServerStatus, McpToolDescriptor, McpTransportConfig, McpTransportKind, NamespacedMcpTool,
    DEFAULT_INIT_TIMEOUT_MS,
};
