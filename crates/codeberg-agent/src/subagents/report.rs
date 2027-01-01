//! Subagent report types, activity labeling, and live preview truncation.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::roles::SubagentRole;

/// Characters repeated in later live progress snapshots after the first full copy.
pub const PREVIEW_CHARS: usize = 280;

/// Lifecycle status of one subagent execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SubagentStatus {
    Queued,
    Running,
    Completed,
    Incomplete,
    Failed,
}

/// Token usage summary attached to a finished subagent report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// Wire-compatible progress row and final report matching `run_replay::salvage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentReport {
    pub agent_id: String,
    pub description: String,
    pub agent_type: SubagentRole,
    pub status: SubagentStatus,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_truncated: Option<bool>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,

    pub tool_calls: usize,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<usize>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<SubagentUsage>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
}

impl SubagentReport {
    /// Constructs an initial `queued` progress row before acquiring a concurrency slot.
    pub fn queued(agent_id: String, description: String, agent_type: SubagentRole) -> Self {
        Self {
            agent_id,
            description,
            agent_type,
            status: SubagentStatus::Queued,
            report: None,
            report_truncated: None,
            error: None,
            tool_calls: 0,
            steps: None,
            activity: None,
            started_at: None,
            elapsed_ms: None,
            usage: None,
            transcript: None,
        }
    }
}

/// Formats a concise human label for a subagent tool call (`tool · detail`).
pub fn activity_label(name: &str, input: &Value) -> String {
    let detail = ["query", "pattern", "path", "name", "url", "description"]
        .iter()
        .find_map(|key| input.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|text| !text.is_empty());

    match detail {
        Some(text) => {
            let clipped: String = text.chars().take(80).collect();
            format!("{name} · {clipped}")
        }
        None => name.to_owned(),
    }
}

/// Sends a finished report in full once, then truncates later live snapshots to a preview.
pub fn preview_once(item: &SubagentReport, sent_full: &mut HashSet<String>) -> SubagentReport {
    let Some(report) = &item.report else {
        return item.clone();
    };

    if report.chars().count() <= PREVIEW_CHARS {
        return item.clone();
    }

    if sent_full.insert(item.agent_id.clone()) {
        return item.clone();
    }

    let preview: String = report.chars().take(PREVIEW_CHARS).collect();
    let mut copy = item.clone();
    copy.report = Some(format!("{preview}…"));
    copy.report_truncated = Some(true);

    copy
}
