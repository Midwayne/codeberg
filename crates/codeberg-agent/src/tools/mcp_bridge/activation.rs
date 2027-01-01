//! Scoped MCP tool activation state and `ToolExecutor` wrapper isolated from project-wide state.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use codeberg_mcp::is_deferred_mcp_tool;
use serde_json::{json, Value};

use super::LOAD_MCP_TOOLS;
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};

/// Thread-safe activation set tracking deferred MCP tools loaded within one scope or subagent.
#[derive(Debug, Default, Clone)]
pub struct McpActivationState {
    active: Arc<Mutex<Vec<String>>>,
}

impl McpActivationState {
    /// Creates an empty scoped activation state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns currently activated deferred MCP tool names in activation order.
    pub fn active_tool_names(&self) -> Vec<String> {
        self.active
            .lock()
            .expect("mcp activation state mutex poisoned")
            .clone()
    }

    /// Clears all activated tool names in this scope.
    pub fn clear(&self) {
        self.active
            .lock()
            .expect("mcp activation state mutex poisoned")
            .clear();
    }

    /// Activates requested `names` that exist in `callable`, returning `(loaded, missing)`.
    pub fn activate(
        &self,
        names: &[String],
        callable: &BTreeSet<String>,
    ) -> (Vec<String>, Vec<String>) {
        let mut order = self
            .active
            .lock()
            .expect("mcp activation state mutex poisoned");

        activate_into(&mut order, names, callable)
    }

    /// Selects active tools for the next step, keeping non-MCP tools plus activated and
    /// transcript-referenced MCP tools. Returns `None` when `all_names` has no deferred MCP tools.
    pub fn select_active_tools(
        &self,
        all_names: &[String],
        referenced: &[String],
    ) -> Option<Vec<String>> {
        let active = self.active_tool_names();
        select_active_tool_names(all_names, &active, referenced)
    }
}

/// Activates valid names from `names` into `order`, deduplicating and preserving order.
pub(super) fn activate_into(
    order: &mut Vec<String>,
    names: &[String],
    callable: &BTreeSet<String>,
) -> (Vec<String>, Vec<String>) {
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

/// Filters `all_names` to non-MCP tools plus any deferred MCP tool in `active` or `referenced`.
pub(super) fn select_active_tool_names(
    all_names: &[String],
    active: &[String],
    referenced: &[String],
) -> Option<Vec<String>> {
    if !all_names.iter().any(|name| is_deferred_mcp_tool(name)) {
        return None;
    }

    let mut keep: BTreeSet<&str> = referenced.iter().map(String::as_str).collect();

    for name in active {
        keep.insert(name.as_str());
    }

    let selected = all_names
        .iter()
        .filter(|name| !is_deferred_mcp_tool(name) || keep.contains(name.as_str()))
        .cloned()
        .collect();

    Some(selected)
}

/// Builds the canonical `ToolSpec` for `load_mcp_tools`.
pub(super) fn load_mcp_tools_spec() -> ToolSpec {
    ToolSpec {
        name: LOAD_MCP_TOOLS.to_string(),
        description: "Activate MCP tools so they can be called on the next step. \
            Pass callable names (mcp_<server>_<tool>)."
            .to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "names": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Callable MCP tool names, for example mcp_github_list_issues."
                }
            },
            "required": ["names"]
        }),
        read_only: true,
        title: None,
    }
}

/// Scoped `load_mcp_tools` executor that only permits loading tools present in a caller's
/// `ToolRegistry` and records activations into an isolated [`McpActivationState`].
pub struct ScopedLoadMcpToolsExecutor {
    allowed_mcp: BTreeSet<String>,
    state: McpActivationState,
}

impl ScopedLoadMcpToolsExecutor {
    /// Creates a scoped loader permitting only deferred MCP tools in `allowed_mcp`.
    pub fn new(allowed_mcp: BTreeSet<String>, state: McpActivationState) -> Self {
        Self { allowed_mcp, state }
    }

    /// Creates a scoped loader permitting only deferred MCP tools registered in `registry`.
    pub fn for_registry(registry: &ToolRegistry, state: McpActivationState) -> Self {
        let allowed_mcp = registry
            .names()
            .into_iter()
            .filter(|name| is_deferred_mcp_tool(name))
            .collect();

        Self { allowed_mcp, state }
    }

    /// Returns a handle to the isolated activation state updated by this executor.
    pub fn state(&self) -> McpActivationState {
        self.state.clone()
    }
}

#[async_trait]
impl ToolExecutor for ScopedLoadMcpToolsExecutor {
    fn spec(&self) -> ToolSpec {
        load_mcp_tools_spec()
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        let Some(raw_names) = args.get("names").and_then(Value::as_array) else {
            return ToolOutcome::error(
                "invalid_arguments",
                "load_mcp_tools requires a 'names' array of tool name strings.",
            );
        };

        let names: Vec<String> = raw_names
            .iter()
            .filter_map(|v| v.as_str().map(ToOwned::to_owned))
            .collect();

        let (loaded, missing) = self.state.activate(&names, &self.allowed_mcp);

        ToolOutcome::ok(json!({
            "loaded": loaded,
            "missing": missing,
            "unavailable": [],
            "note": "Loaded tools are callable on your next step.",
        }))
    }
}
