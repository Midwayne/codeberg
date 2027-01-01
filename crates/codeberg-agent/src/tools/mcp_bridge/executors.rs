//! `ToolExecutor` wrappers for namespaced MCP tools and `load_mcp_tools`.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use codeberg_mcp::{McpPool, McpServerStatus, NamespacedMcpTool};
use serde_json::{json, Value};

use super::{McpBridge, LOAD_MCP_TOOLS};
use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

pub(super) struct McpToolExecutor {
    pool: Arc<McpPool>,
    default_project_key: String,
    entry: NamespacedMcpTool,
}

impl McpToolExecutor {
    pub(super) fn new(
        pool: Arc<McpPool>,
        default_project_key: String,
        entry: NamespacedMcpTool,
    ) -> Self {
        Self {
            pool,
            default_project_key,
            entry,
        }
    }
}

#[async_trait]
impl ToolExecutor for McpToolExecutor {
    fn spec(&self) -> ToolSpec {
        let server = &self.entry.descriptor.server;
        let prefix = format!("MCP server \"{server}\"");
        let description = match self.entry.descriptor.description.as_deref() {
            Some(desc) if !desc.trim().is_empty() => format!("{prefix}: {desc}"),
            _ => prefix,
        };

        ToolSpec {
            name: self.entry.namespaced_name.clone(),
            description,
            input_schema: self.entry.descriptor.input_schema.clone(),
            read_only: self.entry.descriptor.is_read_only(),
            title: None,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let project = ctx
            .project_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .unwrap_or(&self.default_project_key);

        match self
            .pool
            .call_tool(
                project,
                &self.entry.namespaced_name,
                args,
                ctx.cancel.clone(),
            )
            .await
        {
            Ok(result) if result.is_error => {
                let text = result.text_content();
                let message = if text.trim().is_empty() {
                    "the MCP tool reported an error".to_string()
                } else {
                    text
                };

                ToolOutcome::error("mcp_tool_error", message)
            }
            Ok(result) => match serde_json::to_value(result) {
                Ok(value) => ToolOutcome::ok(value),
                Err(err) => ToolOutcome::error("mcp_serialization_error", err.to_string()),
            },
            Err(err) => ToolOutcome::error(err.code(), err.to_string()),
        }
    }
}

pub(super) struct LoadMcpToolsExecutor {
    bridge: Arc<McpBridge>,
}

impl LoadMcpToolsExecutor {
    pub(super) fn new(bridge: Arc<McpBridge>) -> Self {
        Self { bridge }
    }
}

#[async_trait]
impl ToolExecutor for LoadMcpToolsExecutor {
    fn spec(&self) -> ToolSpec {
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

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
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
        let project = self.bridge.resolve_project(ctx);
        let callable: BTreeSet<String> = self
            .bridge
            .pool()
            .list_all_tools(project)
            .await
            .into_iter()
            .map(|t| t.namespaced_name)
            .collect();

        let (loaded, missing) = self.bridge.activate(project, &names, &callable);
        let unavailable: Vec<Value> = self
            .bridge
            .pool()
            .reports(project)
            .await
            .into_iter()
            .filter_map(|report| match report.status {
                McpServerStatus::Unavailable { error } => {
                    Some(json!({ "server": report.name, "error": error }))
                }
                McpServerStatus::Connected { .. }
                | McpServerStatus::Disabled
                | McpServerStatus::Closed => None,
            })
            .collect();

        ToolOutcome::ok(json!({
            "loaded": loaded,
            "missing": missing,
            "unavailable": unavailable,
            "note": "Loaded tools are callable on your next step.",
        }))
    }
}
