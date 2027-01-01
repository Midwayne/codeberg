//! Token breakdown report matching `agent/src/core/request-budget/breakdown.ts`.

use chrono::Utc;
use serde::{Deserialize, Serialize};

use super::clear::{is_cleared_text, CLEAR_TRIGGER};
use super::estimate::{estimate_message, estimate_schemas, estimate_tokens, part_tokens};
use super::plan::request_limits;
use super::profile::ModelProfile;
use super::types::{BudgetPart, BudgetRequest, BudgetRole, BudgetToolOutput, ModelUsage};
use crate::context::is_spill_preview;

/// Stable and dynamic portions of the system prompt for breakdown accounting.
#[derive(Debug, Clone, Default)]
pub struct SystemDescription {
    pub stable: String,
    pub context: String,
}

/// Token totals across all 8 request buckets matching `report.ts`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextBreakdown {
    pub instructions: usize,
    pub context: usize,
    pub tools: usize,
    pub conversation: usize,
    pub tool_results: usize,
    pub cleared: usize,
    pub summary: usize,
    pub attachments: usize,
}

impl ContextBreakdown {
    pub fn total(&self) -> usize {
        self.instructions
            + self.context
            + self.tools
            + self.conversation
            + self.tool_results
            + self.cleared
            + self.summary
            + self.attachments
    }
}

/// Message and tool-result counts accompanying a breakdown report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextCounts {
    pub messages: usize,
    pub tool_results: usize,
    pub cleared: usize,
    pub spilled: usize,
}

/// Provider-reported token counts attached to a report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageReport {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<usize>,
}

/// Full breakdown of one request measured at the provider boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextRequestReport {
    pub at: i64,
    pub model: String,
    pub window: usize,
    pub ceiling: usize,
    pub clear_at: usize,
    pub estimated: usize,
    pub breakdown: ContextBreakdown,
    pub counts: ContextCounts,
    pub summarized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<ContextUsageReport>,
}

/// Break one request into estimated token buckets plus optional provider usage.
pub fn context_report(
    request: &BudgetRequest,
    profile: &ModelProfile,
    model_name: &str,
    system: &SystemDescription,
    usage: Option<&ModelUsage>,
) -> ContextRequestReport {
    let limits = request_limits(request, profile);
    let mut breakdown = ContextBreakdown {
        tools: estimate_schemas(request),
        ..Default::default()
    };
    let mut counts = ContextCounts::default();

    let system_total: usize = request
        .prompt
        .iter()
        .filter(|msg| msg.role == BudgetRole::System)
        .map(estimate_message)
        .sum();
    breakdown.instructions = system_total.min(estimate_tokens(&system.stable));
    breakdown.context = system_total.saturating_sub(breakdown.instructions);

    for message in request
        .prompt
        .iter()
        .filter(|m| m.role != BudgetRole::System)
    {
        counts.messages += 1;
        breakdown.conversation += 8;

        for part in &message.content {
            add_part(&mut breakdown, &mut counts, part);
        }
    }

    let estimated = breakdown.total();
    let summarized = breakdown.summary > 0;

    ContextRequestReport {
        at: Utc::now().timestamp_millis(),
        model: model_name.to_owned(),
        window: limits.window,
        ceiling: limits.ceiling,
        clear_at: (limits.ceiling as f64 * CLEAR_TRIGGER).floor() as usize,
        estimated,
        breakdown,
        counts,
        summarized,
        usage: usage.map(|u| ContextUsageReport {
            input: u.input_total,
            cache_read: u.cache_read,
            cache_write: u.cache_write,
            output: u.output_total,
        }),
    }
}

fn add_part(breakdown: &mut ContextBreakdown, counts: &mut ContextCounts, part: &BudgetPart) {
    let tokens = part_tokens(part);

    match part {
        BudgetPart::File { .. } | BudgetPart::ReasoningFile { .. } => {
            breakdown.attachments += tokens;
        }
        BudgetPart::Text { text } if text.contains("<history_file>") => {
            breakdown.summary += tokens;
        }
        BudgetPart::ToolResult { output, .. } => {
            counts.tool_results += 1;

            if let BudgetToolOutput::Text { value } = output {
                if is_cleared_text(value) {
                    counts.cleared += 1;
                    breakdown.cleared += tokens;
                    return;
                }

                if is_spill_preview(value) {
                    counts.spilled += 1;
                }
            }

            breakdown.tool_results += tokens;
        }
        _ => breakdown.conversation += tokens,
    }
}
