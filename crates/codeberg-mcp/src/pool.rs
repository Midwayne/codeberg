//! Project-scoped MCP connection pool with config-fingerprint hot reload and clean shutdown.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::{Mutex, RwLock};
use tokio_util::sync::CancellationToken;

use crate::connection::{McpConnection, McpConnector};
use crate::error::McpError;
use crate::pool_entry::{build_entry, close_connections, ProjectEntry};
use crate::rmcp_client::RmcpConnector;
use crate::types::{McpCallResult, McpConfig, McpServerReport, NamespacedMcpTool};

/// Caches active MCP server connections per project and hot-reloads on fingerprint change.
pub struct McpPool {
    connector: Arc<dyn McpConnector>,
    projects: RwLock<BTreeMap<String, ProjectEntry>>,
    sync_locks: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
    shutdown_generation: AtomicU64,
}

impl McpPool {
    /// Creates a pool backed by the real [`RmcpConnector`].
    pub fn new() -> Self {
        Self::with_connector(Arc::new(RmcpConnector))
    }

    /// Creates a pool with a custom [`McpConnector`] (useful for tests).
    pub fn with_connector(connector: Arc<dyn McpConnector>) -> Self {
        Self {
            connector,
            projects: RwLock::new(BTreeMap::new()),
            sync_locks: Mutex::new(BTreeMap::new()),
            shutdown_generation: AtomicU64::new(0),
        }
    }

    /// Ensures active connections for `project_key` match `config.fingerprint`.
    ///
    /// Reuses existing connections when the fingerprint is unchanged. When the fingerprint
    /// changes, tears down the previous connections before connecting the new configuration.
    pub async fn sync_project(
        &self,
        project_key: &str,
        config: &McpConfig,
    ) -> Vec<McpServerReport> {
        let project_lock = self.project_lock(project_key).await;
        let _guard = project_lock.lock().await;

        {
            let projects = self.projects.read().await;

            if let Some(existing) = projects.get(project_key) {
                if existing.fingerprint == config.fingerprint {
                    return existing.reports();
                }
            }
        }

        let (previous, start_gen) = {
            let mut projects = self.projects.write().await;
            let gen_now = self.shutdown_generation.load(Ordering::Acquire);
            (projects.remove(project_key), gen_now)
        };

        if let Some(entry) = previous {
            close_connections(entry.connections()).await;
        }

        let next = build_entry(self.connector.as_ref(), config).await;
        let reports = next.reports();

        let raced_entry = {
            let mut projects = self.projects.write().await;

            if self.shutdown_generation.load(Ordering::Acquire) != start_gen {
                Some(next)
            } else {
                projects.insert(project_key.to_string(), next);
                None
            }
        };

        if let Some(stale) = raced_entry {
            close_connections(stale.connections()).await;
            return Vec::new();
        }

        reports
    }

    /// Returns all currently cached collision-safe namespaced tools for `project_key`.
    pub async fn list_all_tools(&self, project_key: &str) -> Vec<NamespacedMcpTool> {
        let projects = self.projects.read().await;

        projects
            .get(project_key)
            .map(|entry| entry.tools.clone())
            .unwrap_or_default()
    }

    /// Returns the latest status report for each configured server in `project_key`.
    pub async fn reports(&self, project_key: &str) -> Vec<McpServerReport> {
        let projects = self.projects.read().await;

        projects
            .get(project_key)
            .map(ProjectEntry::reports)
            .unwrap_or_default()
    }

    /// Invokes a namespaced MCP tool (`mcp_<server>_<tool>`) on its owning server.
    pub async fn call_tool(
        &self,
        project_key: &str,
        namespaced_name: &str,
        args: Value,
        cancel: CancellationToken,
    ) -> Result<McpCallResult, McpError> {
        if cancel.is_cancelled() {
            return Err(McpError::Cancelled);
        }

        let (connection, raw_tool) = self.resolve_route(project_key, namespaced_name).await?;

        connection.call_tool(&raw_tool, args, cancel).await
    }

    /// Closes and evicts all active MCP connections for one project.
    pub async fn shutdown_project(&self, project_key: &str) {
        {
            let project_lock = self.project_lock(project_key).await;
            let _guard = project_lock.lock().await;
            let removed = self.projects.write().await.remove(project_key);

            if let Some(entry) = removed {
                close_connections(entry.connections()).await;
            }
        }

        self.prune_unused_lock(project_key).await;
    }

    /// Closes and evicts all active MCP connections across every project.
    pub async fn shutdown_all(&self) {
        let drained: Vec<ProjectEntry> = {
            let mut projects = self.projects.write().await;
            self.shutdown_generation.fetch_add(1, Ordering::AcqRel);
            std::mem::take(&mut *projects).into_values().collect()
        };

        self.prune_unused_locks().await;

        let connections: Vec<Arc<dyn McpConnection>> = drained
            .into_iter()
            .flat_map(|entry| entry.connections())
            .collect();

        close_connections(connections).await;
    }

    async fn resolve_route(
        &self,
        project_key: &str,
        namespaced_name: &str,
    ) -> Result<(Arc<dyn McpConnection>, String), McpError> {
        let projects = self.projects.read().await;
        let entry = projects
            .get(project_key)
            .ok_or_else(|| McpError::ServerNotFound(project_key.to_string()))?;
        let route = entry
            .routes
            .get(namespaced_name)
            .ok_or_else(|| McpError::ToolNotFound(namespaced_name.to_string()))?;
        let connection = entry
            .servers
            .get(&route.server)
            .and_then(|server| server.connection.clone())
            .ok_or_else(|| McpError::ServerNotFound(route.server.clone()))?;

        Ok((connection, route.tool.clone()))
    }

    async fn project_lock(&self, project_key: &str) -> Arc<Mutex<()>> {
        let mut locks = self.sync_locks.lock().await;

        locks
            .entry(project_key.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    async fn prune_unused_lock(&self, project_key: &str) {
        let mut locks = self.sync_locks.lock().await;

        if locks
            .get(project_key)
            .is_some_and(|lock| Arc::strong_count(lock) == 1)
        {
            locks.remove(project_key);
        }
    }

    async fn prune_unused_locks(&self) {
        let mut locks = self.sync_locks.lock().await;
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
    }
}

impl Default for McpPool {
    fn default() -> Self {
        Self::new()
    }
}
