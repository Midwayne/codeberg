//! Pure helper functions for `LlmSubagentDriver` tool-call parsing and dynamic MCP filtering.

use std::collections::BTreeSet;

use codeberg_llm::{ContentBlock, Message, TokenUsage, ToolDefinition};
use codeberg_mcp::is_deferred_mcp_tool;
use serde_json::{json, Value};

use crate::tools::core::{ToolOutcome, ToolRegistry};
use crate::tools::mcp_bridge::LOAD_MCP_TOOLS;

use super::report::SubagentUsage;

pub(super) fn accumulate_usage(total: &mut SubagentUsage, usage: &TokenUsage) {
    total.input_tokens = total.input_tokens.saturating_add(usage.input_tokens);
    total.output_tokens = total.output_tokens.saturating_add(usage.output_tokens);
}

pub(super) fn collect_text(content: &[ContentBlock]) -> String {
    content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            ContentBlock::Image { .. }
            | ContentBlock::Reasoning { .. }
            | ContentBlock::RedactedReasoning { .. }
            | ContentBlock::ToolCall { .. }
            | ContentBlock::ToolResult { .. } => None,
        })
        .collect::<Vec<_>>()
        .join("")
}

pub(super) fn collect_tool_calls(content: &[ContentBlock]) -> Vec<(String, String, Value)> {
    content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::ToolCall {
                id,
                name,
                arguments,
                ..
            } => Some((id.clone(), name.clone(), arguments.clone())),
            ContentBlock::Text { .. }
            | ContentBlock::Image { .. }
            | ContentBlock::Reasoning { .. }
            | ContentBlock::RedactedReasoning { .. }
            | ContentBlock::ToolResult { .. } => None,
        })
        .collect()
}

pub(super) fn outcome_to_tool_content(outcome: ToolOutcome) -> (Value, bool) {
    match outcome {
        ToolOutcome::Ok { output, .. } => (output, false),
        ToolOutcome::Error { code, message } => (
            json!({ "error": { "code": code, "message": message } }),
            true,
        ),
    }
}

/// Seeds active deferred MCP tool names from prior calls or `load_mcp_tools` results in `history`.
pub(super) fn collect_active_mcp_from_history(history: &[Message]) -> BTreeSet<String> {
    let mut active = BTreeSet::new();

    for message in history {
        for block in &message.content {
            match block {
                ContentBlock::ToolCall { name, .. } if is_deferred_mcp_tool(name) => {
                    active.insert(name.clone());
                }
                ContentBlock::ToolResult {
                    name: Some(tool_name),
                    content,
                    is_error: false,
                    ..
                } if tool_name == LOAD_MCP_TOOLS => {
                    record_loaded_mcp_names(content, &mut active);
                }
                ContentBlock::Text { .. }
                | ContentBlock::Image { .. }
                | ContentBlock::Reasoning { .. }
                | ContentBlock::RedactedReasoning { .. }
                | ContentBlock::ToolCall { .. }
                | ContentBlock::ToolResult { .. } => {}
            }
        }
    }

    active
}

/// Extracts successfully loaded MCP tool names from a `load_mcp_tools` output payload.
pub(super) fn record_loaded_mcp_names(output: &Value, active: &mut BTreeSet<String>) {
    let Some(loaded) = output.get("loaded").and_then(Value::as_array) else {
        return;
    };

    for name in loaded.iter().filter_map(Value::as_str) {
        if is_deferred_mcp_tool(name) {
            active.insert(name.to_owned());
        }
    }
}

/// Computes step-fresh `ToolDefinition`s, hiding inactive deferred MCP tools when `load_mcp_tools`
/// is offered in `registry`.
pub(super) fn active_tool_definitions(
    registry: &ToolRegistry,
    active_mcp: &BTreeSet<String>,
) -> Vec<ToolDefinition> {
    let defer_mcp = registry.get(LOAD_MCP_TOOLS).is_some();

    registry
        .llm_definitions()
        .into_iter()
        .filter(|def| {
            !defer_mcp || !is_deferred_mcp_tool(&def.name) || active_mcp.contains(&def.name)
        })
        .collect()
}

/// Returns true when every tool call in `calls` resolves to a registered `read_only` tool.
pub(super) fn all_calls_read_only(
    registry: &ToolRegistry,
    calls: &[(String, String, Value)],
) -> bool {
    calls.len() > 1
        && calls
            .iter()
            .all(|(_, name, _)| registry.get(name).is_some_and(|tool| tool.spec().read_only))
}
