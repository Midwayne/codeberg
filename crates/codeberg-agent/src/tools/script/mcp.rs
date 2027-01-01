//! Read-only built-in and MCP tool gating for `run_script`.

use async_trait::async_trait;
use serde_json::Value;

use super::config::SCRIPT_TOOL;
use crate::tools::core::ToolSpec;

const BACKGROUND_CONTROLS: &[&str] = &[
    "start_background_tool",
    "background_tool_status",
    "cancel_background_tool",
    "sleep_agent",
    "schedule_run",
    "list_scheduled_runs",
    "cancel_scheduled_run",
    "load_mcp_tools",
    "batch",
    "batch_lookup",
];

/// Dynamic provider returning loaded MCP tools currently callable from `run_script`.
#[async_trait]
pub trait ScriptMcpProvider: Send + Sync {
    /// Returns sorted namespaced MCP tool names that are loaded and either read-only
    /// or owned by a trusted server.
    async fn script_mcp_names(&self, project_key: &str) -> Vec<String>;

    /// Scoped variant isolating loaded MCP tool names to optional `scope_id`.
    async fn script_mcp_names_for_scope(
        &self,
        project_key: &str,
        scope_id: Option<&str>,
    ) -> Vec<String> {
        let _ = scope_id;
        self.script_mcp_names(project_key).await
    }
}

/// Returns `true` when a non-MCP tool may be called from `run_script`.
///
/// Mirrors `agent/src/core/tools/batch.ts` `isBatchable` plus `ToolSpec::read_only`.
pub fn is_script_builtin_allowed(spec: &ToolSpec) -> bool {
    let name = spec.name.as_str();

    spec.read_only
        && name != SCRIPT_TOOL
        && !BACKGROUND_CONTROLS.contains(&name)
        && !name.starts_with("browser_")
        && !name.starts_with("mcp_")
        && !name.starts_with("canvas_")
}

/// Extracts the error message from an MCP `isError: true` payload, if present.
pub fn mcp_error_text(result: &Value) -> Option<String> {
    if result.get("isError").and_then(Value::as_bool) != Some(true) {
        return None;
    }

    let mut parts = Vec::new();

    if let Some(items) = result.get("content").and_then(Value::as_array) {
        for item in items {
            if item.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    parts.push(text);
                }
            }
        }
    }

    let joined = parts.join("\n").trim().to_string();

    if joined.is_empty() {
        Some("the MCP tool reported an error".to_string())
    } else {
        Some(joined)
    }
}
