//! Bridge exposing `codeberg_mcp::McpPool` servers as native `ToolExecutor` instances.

mod executors;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use codeberg_mcp::{is_deferred_mcp_tool, McpPool, McpServerReport, NamespacedMcpTool};

use self::executors::{LoadMcpToolsExecutor, McpToolExecutor};
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolRegistry};
use crate::tools::script::ScriptMcpProvider;

/// Deferred-activation loader tool name matching `agent/src/core/mcp/tools/activation.ts`.
pub const LOAD_MCP_TOOLS: &str = "load_mcp_tools";

/// Bridges a shared [`McpPool`] into `ToolExecutor`s with per-project dynamic activation.
pub struct McpBridge {
    pool: Arc<McpPool>,
    default_project_key: String,
    trusted_servers: BTreeSet<String>,
    activated: Mutex<BTreeMap<String, Vec<String>>>,
}

impl McpBridge {
    /// Creates a bridge using `default_project_key` whenever `ToolCallContext::project_id` is absent.
    pub fn new(pool: Arc<McpPool>, default_project_key: impl Into<String>) -> Self {
        Self {
            pool,
            default_project_key: default_project_key.into(),
            trusted_servers: BTreeSet::new(),
            activated: Mutex::new(BTreeMap::new()),
        }
    }

    /// Marks MCP server names whose loaded tools scripts may call without `readOnlyHint`.
    pub fn with_trusted_servers<I, S>(mut self, servers: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.trusted_servers = servers.into_iter().map(Into::into).collect();

        self
    }

    /// Returns all collision-safe namespaced tools currently cached for `project_key`.
    pub async fn catalog_listing(&self, project_key: &str) -> Vec<NamespacedMcpTool> {
        self.pool.list_all_tools(project_key).await
    }

    /// Returns server connection reports for `project_key`.
    pub async fn reports(&self, project_key: &str) -> Vec<McpServerReport> {
        self.pool.reports(project_key).await
    }

    /// Returns namespaced MCP tools activated via `load_mcp_tools` for `project_key`.
    pub fn active_tool_names(&self, project_key: &str) -> Vec<String> {
        self.activated
            .lock()
            .expect("mcp bridge activation mutex poisoned")
            .get(project_key)
            .cloned()
            .unwrap_or_default()
    }

    /// Clears activation state for `project_key` (for example after project removal or reload).
    pub fn reset_project(&self, project_key: &str) {
        self.activated
            .lock()
            .expect("mcp bridge activation mutex poisoned")
            .remove(project_key);
    }

    /// Selects tool names to expose on the next model step, keeping non-MCP tools plus
    /// loaded and transcript-referenced MCP tools. Returns `None` if no deferred MCP tools exist.
    pub fn select_active_tools(
        &self,
        project_key: &str,
        all_names: &[String],
        referenced: &[String],
    ) -> Option<Vec<String>> {
        if !all_names.iter().any(|name| is_deferred_mcp_tool(name)) {
            return None;
        }

        let mut keep: BTreeSet<&str> = referenced.iter().map(String::as_str).collect();
        let active = self.active_tool_names(project_key);

        for name in &active {
            keep.insert(name.as_str());
        }

        let selected = all_names
            .iter()
            .filter(|name| !is_deferred_mcp_tool(name) || keep.contains(name.as_str()))
            .cloned()
            .collect();

        Some(selected)
    }

    /// Returns loaded MCP tool names callable from `run_script`: those marked read-only or
    /// belonging to a server in `trusted_servers`, sorted deterministically.
    pub async fn script_callable_mcp_names(&self, project_key: &str) -> Vec<String> {
        let active: BTreeSet<String> = self.active_tool_names(project_key).into_iter().collect();

        if active.is_empty() {
            return Vec::new();
        }

        let mut allowed: Vec<String> = self
            .pool
            .list_all_tools(project_key)
            .await
            .into_iter()
            .filter(|entry| active.contains(&entry.namespaced_name))
            .filter(|entry| {
                entry.descriptor.is_read_only()
                    || self.trusted_servers.contains(&entry.descriptor.server)
            })
            .map(|entry| entry.namespaced_name)
            .collect();

        allowed.sort();

        allowed
    }

    /// Builds `load_mcp_tools` and one executor per discovered namespaced MCP tool.
    pub async fn build_executors(
        self: &Arc<Self>,
        project_key: &str,
    ) -> Vec<Arc<dyn ToolExecutor>> {
        let tools = self.pool.list_all_tools(project_key).await;
        let has_servers = !self.pool.reports(project_key).await.is_empty();
        let mut executors: Vec<Arc<dyn ToolExecutor>> = Vec::new();

        for entry in tools {
            executors.push(Arc::new(McpToolExecutor::new(
                Arc::clone(&self.pool),
                self.default_project_key.clone(),
                entry,
            )));
        }

        if has_servers || !executors.is_empty() {
            executors.push(Arc::new(LoadMcpToolsExecutor::new(Arc::clone(self))));
        }

        executors
    }

    /// Registers discovered MCP executors into `registry` without overwriting built-ins.
    pub async fn register_into(self: &Arc<Self>, project_key: &str, registry: &mut ToolRegistry) {
        for executor in self.build_executors(project_key).await {
            let name = executor.spec().name;

            if registry.get(&name).is_none() {
                registry.register(executor);
            }
        }
    }

    pub(super) fn pool(&self) -> &Arc<McpPool> {
        &self.pool
    }

    pub(super) fn resolve_project<'a>(&'a self, ctx: &'a ToolCallContext) -> &'a str {
        ctx.project_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .unwrap_or(&self.default_project_key)
    }

    pub(super) fn activate(
        &self,
        project_key: &str,
        names: &[String],
        callable: &BTreeSet<String>,
    ) -> (Vec<String>, Vec<String>) {
        let mut guard = self
            .activated
            .lock()
            .expect("mcp bridge activation mutex poisoned");
        let order = guard.entry(project_key.to_string()).or_default();

        let mut loaded = Vec::new();
        let mut missing = Vec::new();
        let mut seen = BTreeSet::new();

        for raw in names {
            let name = raw.trim();

            if name.is_empty() || !seen.insert(name.to_string()) {
                continue;
            }

            if !callable.contains(name) {
                missing.push(name.to_string());
                continue;
            }

            if !order.iter().any(|existing| existing == name) {
                order.push(name.to_string());
            }

            loaded.push(name.to_string());
        }

        (loaded, missing)
    }
}

#[async_trait]
impl ScriptMcpProvider for McpBridge {
    async fn script_mcp_names(&self, project_key: &str) -> Vec<String> {
        self.script_callable_mcp_names(project_key).await
    }
}
