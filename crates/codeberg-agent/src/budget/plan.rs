//! Tool-result clearing plan and request limit calculations.

use std::collections::HashSet;

use super::profile::{budget_window, ModelProfile, DEFAULT_MAX_OUTPUT_TOKENS};
use super::types::{BudgetMessage, BudgetPart, BudgetRequest, BudgetRole};

/// The newest tool results always stay verbatim.
pub const KEEP_RESULTS: usize = 4;

/// Current-turn cleared boundary moves in whole blocks to preserve cached prefixes.
pub const CLEAR_BLOCK: usize = 8;

const RESERVE_FRACTION: f64 = 0.15;
const CEILING_FRACTION: f64 = 0.85;
const RECOVERY_TOOLS: &[&str] = &["context_read", "context_tail", "context_grep"];

/// Computed window, output reserve, and prompt compaction ceiling for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestLimits {
    pub window: usize,
    pub reserve: usize,
    pub ceiling: usize,
}

/// Options controlling which tool results may be cleared to file pointers.
#[derive(Debug, Clone, Default)]
pub struct ClearOptions {
    /// Clear older results from turns before the latest user message (default true).
    pub earlier: Option<bool>,
    /// Also clear older results from the turn in progress in whole blocks.
    pub current_turn: bool,
    /// Tool call ids explicitly kept by the agent (`context_keep`).
    pub keep: HashSet<String>,
    /// Tool call ids explicitly released by the agent (`context_release`).
    pub release: HashSet<String>,
}

/// Compute `window`, `reserve`, and compaction `ceiling` matching `retry.ts`.
pub fn request_limits(request: &BudgetRequest, profile: &ModelProfile) -> RequestLimits {
    let window = budget_window(profile);
    let max_out = request
        .max_output_tokens
        .unwrap_or(DEFAULT_MAX_OUTPUT_TOKENS);
    let reserve_cap = (window as f64 * RESERVE_FRACTION).floor() as usize;
    let reserve = max_out.min(reserve_cap).max(1);
    let budget_floor = (window as f64 * CEILING_FRACTION).floor() as usize;
    let ceiling = budget_floor.saturating_sub(reserve).max(1);

    RequestLimits {
        window,
        reserve,
        ceiling,
    }
}

/// Decide, in prompt order, whether each `tool-result` part may be cleared.
pub fn clear_plan(prompt: &[BudgetMessage], options: &ClearOptions) -> Vec<bool> {
    let turn_start = last_user_index(prompt);
    let earlier = collect_tool_results(&prompt[..turn_start]);
    let current = collect_tool_results(&prompt[turn_start..]);

    let clear_earlier = options.earlier.unwrap_or(true);
    let earlier_clearable = if clear_earlier {
        earlier.len().saturating_sub(KEEP_RESULTS)
    } else {
        0
    };

    let current_clearable = if options.current_turn {
        let excess = current.len().saturating_sub(KEEP_RESULTS);
        (excess / CLEAR_BLOCK) * CLEAR_BLOCK
    } else {
        0
    };

    let mut decisions = Vec::with_capacity(earlier.len() + current.len());

    for (index, (call_id, _)) in earlier.iter().enumerate() {
        let automatic = index < earlier_clearable;
        decisions.push(is_selected(call_id, automatic, options));
    }

    for (index, (call_id, tool_name)) in current.iter().enumerate() {
        let automatic = index < current_clearable && !RECOVERY_TOOLS.contains(tool_name);
        decisions.push(is_selected(call_id, automatic, options));
    }

    decisions
}

/// Index of the most recent user message, or `0` if none exists.
pub fn last_user_index(prompt: &[BudgetMessage]) -> usize {
    prompt
        .iter()
        .rposition(|message| message.role == BudgetRole::User)
        .unwrap_or(0)
}

fn is_selected(call_id: &str, automatic: bool, options: &ClearOptions) -> bool {
    if options.keep.contains(call_id) {
        return false;
    }

    automatic || options.release.contains(call_id)
}

fn collect_tool_results(messages: &[BudgetMessage]) -> Vec<(&str, &str)> {
    let mut out = Vec::new();

    for message in messages {
        if message.role != BudgetRole::Tool {
            continue;
        }

        for part in &message.content {
            if let BudgetPart::ToolResult {
                tool_call_id,
                tool_name,
                ..
            } = part
            {
                out.push((tool_call_id.as_str(), tool_name.as_str()));
            }
        }
    }

    out
}
