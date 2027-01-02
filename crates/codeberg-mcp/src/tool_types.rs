//! Tool descriptor, invocation result, and namespaced tool types for MCP.

use rmcp::model::{CallToolResult as RmcpCallToolResult, Tool as RmcpTool};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::names::mcp_tool_name;

/// Normalized descriptor for a tool discovered from an MCP server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDescriptor {
    pub server: String,
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
}

impl McpToolDescriptor {
    /// Converts an `rmcp` protocol tool definition into Codeberg's descriptor.
    pub fn from_rmcp(server: impl Into<String>, tool: &RmcpTool) -> Self {
        let input_schema = serde_json::to_value(&tool.input_schema)
            .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));

        let read_only_hint = tool
            .annotations
            .as_ref()
            .and_then(|annotations| annotations.read_only_hint);

        Self {
            server: server.into(),
            name: tool.name.to_string(),
            description: tool.description.as_ref().map(ToString::to_string),
            input_schema,
            read_only_hint,
        }
    }

    /// Returns `true` only when the server explicitly annotated this tool as read-only.
    pub fn is_read_only(&self) -> bool {
        self.read_only_hint == Some(true)
    }

    /// Computes the default sanitized provider-safe tool name (`mcp_<server>_<tool>`).
    pub fn namespaced_name(&self) -> String {
        mcp_tool_name(&self.server, &self.name)
    }
}

/// Normalized result returned by an MCP `tools/call` invocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpCallResult {
    pub content: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<Value>,
    pub is_error: bool,
}

impl McpCallResult {
    /// Converts an `rmcp` `CallToolResult` into Codeberg's normalized result type.
    pub fn from_rmcp(result: RmcpCallToolResult) -> Self {
        let content = result
            .content
            .into_iter()
            .filter_map(|block| serde_json::to_value(block).ok())
            .collect();

        Self {
            content,
            structured_content: result.structured_content,
            is_error: result.is_error.unwrap_or(false),
        }
    }

    /// Concatenates any text blocks returned in `content` separated by newlines.
    pub fn text_content(&self) -> String {
        let mut parts = Vec::new();

        for item in &self.content {
            if item.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    parts.push(text);
                }
            }
        }

        parts.join("\n")
    }
}

/// A discovered MCP tool paired with its collision-safe namespaced identifier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamespacedMcpTool {
    pub namespaced_name: String,
    pub descriptor: McpToolDescriptor,
}
