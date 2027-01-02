//! Bridge exposing `codeberg_mcp::McpPool` servers as native `ToolExecutor` instances.

mod activation;
mod executors;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use codeberg_mcp::{McpPool, McpServerReport, NamespacedMcpTool};

use self::activation::{activate_into, select_active_tool_names};
pub use self::activation::{McpActivationState, ScopedLoadMcpToolsExecutor};
use self::executors::{LoadMcpToolsExecutor, McpToolExecutor};
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolRegistry};
use crate::tools::script::ScriptMcpProvider;

/// Deferred-activation loader tool name matching `agent/src/core/mcp/tools/activation.ts`.
pub const LOAD_MCP_TOOLS: &str = "load_mcp_tools";

/// Bridges a shared [`McpPool`] into `ToolExecutor`s with per-project and per-scope dynamic activation.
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

    /// Builds the internal activation storage key for `project_key` and optional run/session `scope_id`.
    pub fn scope_key(project_key: &str, scope_id: Option<&str>) -> String {
        match scope_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(scope) => format!("{project_key}\0{scope}"),
            None => project_key.to_owned(),
        }
    }

    /// Returns namespaced MCP tools activated via `load_mcp_tools` for `project_key`.
    pub fn active_tool_names(&self, project_key: &str) -> Vec<String> {
        self.active_tool_names_for_scope(project_key, None)
    }

    /// Returns namespaced MCP tools activated for `project_key` within optional `scope_id`.
    pub fn active_tool_names_for_scope(
        &self,
        project_key: &str,
        scope_id: Option<&str>,
    ) -> Vec<String> {
        let key = Self::scope_key(project_key, scope_id);

        self.activated
            .lock()
            .expect("mcp bridge activation mutex poisoned")
            .get(&key)
            .cloned()
            .unwrap_or_default()
    }

    /// Clears activation state for `project_key` and all of its nested run/session scopes.
    pub fn reset_project(&self, project_key: &str) {
        let prefix = format!("{project_key}\0");
        let mut guard = self
            .activated
            .lock()
            .expect("mcp bridge activation mutex poisoned");

        guard.retain(|key, _| key != project_key && !key.starts_with(&prefix));
    }

    /// Clears activation state for one run/session scope within `project_key`.
    pub fn reset_scope(&self, project_key: &str, scope_id: &str) {
        let key = Self::scope_key(project_key, Some(scope_id));

        self.activated
            .lock()
            .expect("mcp bridge activation mutex poisoned")
            .remove(&key);
    }

    /// Selects tool names to expose on the next model step, keeping non-MCP tools plus
    /// loaded and transcript-referenced MCP tools. Returns `None` if no deferred MCP tools exist.
    pub fn select_active_tools(
        &self,
        project_key: &str,
        all_names: &[String],
        referenced: &[String],
    ) -> Option<Vec<String>> {
        self.select_active_tools_for_scope(project_key, None, all_names, referenced)
    }

    /// Scoped variant of [`Self::select_active_tools`] isolated to `scope_id`.
    pub fn select_active_tools_for_scope(
        &self,
        project_key: &str,
        scope_id: Option<&str>,
        all_names: &[String],
        referenced: &[String],
    ) -> Option<Vec<String>> {
        let active = self.active_tool_names_for_scope(project_key, scope_id);
        select_active_tool_names(all_names, &active, referenced)
    }

    /// Returns loaded MCP tool names callable from `run_script`: those marked read-only or
    /// belonging to a server in `trusted_servers`, sorted deterministically.
    pub async fn script_callable_mcp_names(&self, project_key: &str) -> Vec<String> {
        self.script_callable_mcp_names_for_scope(project_key, None)
            .await
    }

    /// Scoped variant of [`Self::script_callable_mcp_names`] isolated to `scope_id`.
    pub async fn script_callable_mcp_names_for_scope(
        &self,
        project_key: &str,
        scope_id: Option<&str>,
    ) -> Vec<String> {
        let active: BTreeSet<String> = self
            .active_tool_names_for_scope(project_key, scope_id)
            .into_iter()
            .collect();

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
        scope_id: Option<&str>,
        names: &[String],
        callable: &BTreeSet<String>,
    ) -> (Vec<String>, Vec<String>) {
        let key = Self::scope_key(project_key, scope_id);
        let mut guard = self
            .activated
            .lock()
            .expect("mcp bridge activation mutex poisoned");
        let order = guard.entry(key).or_default();

        activate_into(order, names, callable)
    }
}

#[async_trait]
impl ScriptMcpProvider for McpBridge {
    async fn script_mcp_names(&self, project_key: &str) -> Vec<String> {
        self.script_callable_mcp_names(project_key).await
    }

    async fn script_mcp_names_for_scope(
        &self,
        project_key: &str,
        scope_id: Option<&str>,
    ) -> Vec<String> {
        self.script_callable_mcp_names_for_scope(project_key, scope_id)
            .await
    }
}
