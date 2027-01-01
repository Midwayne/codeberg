//! Per-request context snapshot for `context_status`.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::clear::{is_cleared_text, output_text, CLEAR_TRIGGER, CURRENT_TURN_TRIGGER};
use super::estimate::{canonical_json, estimate_tokens};
use super::plan::last_user_index;
use super::types::{BudgetMessage, BudgetPart, BudgetRole, BudgetToolOutput};
use crate::context::is_spill_preview;

const INPUT_PREVIEW_CHARS: usize = 120;

/// State of a single tool result as carried in the last sent request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResultState {
    Full,
    Spilled,
    Cleared,
}

/// Snapshot metadata for one tool result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultInfo {
    pub id: String,
    pub tool: String,
    pub input: String,
    pub chars: usize,
    pub tokens: usize,
    pub turn: String,
    pub state: ResultState,
    pub kept: bool,
}

/// Context limits and carried tool results for `context_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSnapshot {
    pub window: usize,
    pub ceiling: usize,
    pub estimated: usize,
    pub clear_earlier_at: usize,
    pub clear_current_at: usize,
    pub summarized: bool,
    pub results: Vec<ResultInfo>,
}

/// Build a snapshot of tool results carried by `prompt`.
pub fn context_snapshot(
    prompt: &[BudgetMessage],
    window: usize,
    ceiling: usize,
    estimated: usize,
    keep: &HashSet<String>,
) -> ContextSnapshot {
    let turn_start = last_user_index(prompt);
    let call_inputs = collect_call_inputs(prompt);
    let mut results = Vec::new();

    for (idx, message) in prompt.iter().enumerate() {
        if message.role != BudgetRole::Tool {
            continue;
        }

        let turn = if idx < turn_start {
            "earlier"
        } else {
            "current"
        };

        for part in &message.content {
            if let BudgetPart::ToolResult {
                tool_call_id,
                tool_name,
                output,
            } = part
            {
                let text = output_text(output).unwrap_or_default();
                let state =
                    if matches!(output, BudgetToolOutput::Text { .. }) && is_cleared_text(&text) {
                        ResultState::Cleared
                    } else if is_spill_preview(&text) {
                        ResultState::Spilled
                    } else {
                        ResultState::Full
                    };

                results.push(ResultInfo {
                    id: tool_call_id.clone(),
                    tool: tool_name.clone(),
                    input: call_inputs.get(tool_call_id).cloned().unwrap_or_default(),
                    chars: text.chars().count(),
                    tokens: estimate_tokens(&text),
                    turn: turn.to_owned(),
                    state,
                    kept: keep.contains(tool_call_id),
                });
            }
        }
    }

    let summarized = prompt.iter().any(|msg| {
        msg.role == BudgetRole::User
            && msg.content.iter().any(|part| {
                matches!(part, BudgetPart::Text { text } if text.contains("<conversation_summary>"))
            })
    });

    ContextSnapshot {
        window,
        ceiling,
        estimated,
        clear_earlier_at: (ceiling as f64 * CLEAR_TRIGGER).floor() as usize,
        clear_current_at: (ceiling as f64 * CURRENT_TURN_TRIGGER).floor() as usize,
        summarized,
        results,
    }
}

fn collect_call_inputs(prompt: &[BudgetMessage]) -> HashMap<String, String> {
    let mut inputs = HashMap::new();

    for message in prompt.iter().filter(|m| m.role == BudgetRole::Assistant) {
        for part in &message.content {
            if let BudgetPart::ToolCall {
                tool_call_id,
                input,
                ..
            } = part
            {
                let raw = match input {
                    serde_json::Value::String(s) => s.clone(),
                    other => canonical_json(other),
                };

                let preview = if raw.chars().count() > INPUT_PREVIEW_CHARS {
                    let head: String = raw.chars().take(INPUT_PREVIEW_CHARS).collect();
                    format!("{head}…")
                } else {
                    raw
                };

                inputs.insert(tool_call_id.clone(), preview);
            }
        }
    }

    inputs
}
