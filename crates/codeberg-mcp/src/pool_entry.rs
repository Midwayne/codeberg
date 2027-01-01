//! Cached per-project MCP server entries and connection lifecycle helpers for `McpPool`.

use std::collections::BTreeMap;
use std::sync::Arc;

use futures::future::join_all;

use crate::connection::{McpConnection, McpConnector};
use crate::error::McpError;
use crate::names::assign_namespaced_tools;
use crate::types::{
    McpConfig, McpServerConfig, McpServerReport, McpServerStatus, McpToolDescriptor,
    McpTransportKind, NamespacedMcpTool,
};

pub(crate) struct CachedServer {
    pub transport: McpTransportKind,
    pub status: McpServerStatus,
    pub connection: Option<Arc<dyn McpConnection>>,
}

pub(crate) struct ToolRoute {
    pub server: String,
    pub tool: String,
}

pub(crate) struct ProjectEntry {
    pub fingerprint: String,
    pub servers: BTreeMap<String, CachedServer>,
    pub tools: Vec<NamespacedMcpTool>,
    pub routes: BTreeMap<String, ToolRoute>,
}

impl ProjectEntry {
    pub fn reports(&self) -> Vec<McpServerReport> {
        self.servers
            .iter()
            .map(|(name, entry)| McpServerReport {
                name: name.clone(),
                transport: entry.transport,
                status: entry.status.clone(),
            })
            .collect()
    }

    pub fn connections(&self) -> Vec<Arc<dyn McpConnection>> {
        self.servers
            .values()
            .filter_map(|entry| entry.connection.clone())
            .collect()
    }
}

pub(crate) async fn build_entry(connector: &dyn McpConnector, config: &McpConfig) -> ProjectEntry {
    let mut servers = BTreeMap::new();

    for disabled in &config.disabled_servers {
        servers.insert(
            disabled.name.clone(),
            CachedServer {
                transport: disabled.kind(),
                status: McpServerStatus::Disabled,
                connection: None,
            },
        );
    }

    if !config.enabled || config.servers.is_empty() {
        return ProjectEntry {
            fingerprint: config.fingerprint.clone(),
            servers,
            tools: Vec::new(),
            routes: BTreeMap::new(),
        };
    }

    let results = join_all(
        config
            .servers
            .iter()
            .map(|server| connect_and_list(connector, server)),
    )
    .await;

    let mut discovered: Vec<McpToolDescriptor> = Vec::new();

    for (server, outcome) in config.servers.iter().zip(results) {
        match outcome {
            Ok((connection, tool_list)) => {
                servers.insert(
                    server.name.clone(),
                    CachedServer {
                        transport: server.kind(),
                        status: McpServerStatus::Connected {
                            tool_count: tool_list.len(),
                        },
                        connection: Some(connection),
                    },
                );
                discovered.extend(tool_list);
            }
            Err(err) => {
                servers.insert(
                    server.name.clone(),
                    CachedServer {
                        transport: server.kind(),
                        status: McpServerStatus::Unavailable {
                            error: err.to_string(),
                        },
                        connection: None,
                    },
                );
            }
        }
    }

    let tools = assign_namespaced_tools(discovered);
    let routes = tools
        .iter()
        .map(|entry| {
            (
                entry.namespaced_name.clone(),
                ToolRoute {
                    server: entry.descriptor.server.clone(),
                    tool: entry.descriptor.name.clone(),
                },
            )
        })
        .collect();

    ProjectEntry {
        fingerprint: config.fingerprint.clone(),
        servers,
        tools,
        routes,
    }
}

pub(crate) async fn close_connections(connections: Vec<Arc<dyn McpConnection>>) {
    join_all(connections.into_iter().map(|connection| async move {
        let _ = connection.close().await;
    }))
    .await;
}

async fn connect_and_list(
    connector: &dyn McpConnector,
    server: &McpServerConfig,
) -> Result<(Arc<dyn McpConnection>, Vec<McpToolDescriptor>), McpError> {
    let connection = connector.connect(server).await?;

    match connection.list_tools().await {
        Ok(tools) => Ok((connection, tools)),
        Err(err) => {
            let _ = connection.close().await;
            Err(err)
        }
    }
}
