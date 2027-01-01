//! Interrupted-run settlement matching `backend/src/run_replay/salvage.rs`.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::report::{SubagentReport, SubagentStatus};

/// Canonical error recorded on unfinished subagents when a parent run stops.
pub const INTERRUPTED_REPORT_ERROR: &str = "Interrupted before it finished.";

/// Marks any `queued` or `running` reports as `failed` with the interruption message
/// and strips transient live-only fields (`activity`, `started_at`, `report_truncated`).
pub fn mark_interrupted_reports(reports: &[SubagentReport]) -> Vec<SubagentReport> {
    reports
        .iter()
        .cloned()
        .map(|mut report| {
            report.activity = None;
            report.started_at = None;
            report.report_truncated = None;

            if matches!(
                report.status,
                SubagentStatus::Queued | SubagentStatus::Running
            ) {
                report.status = SubagentStatus::Failed;
                report.error = Some(INTERRUPTED_REPORT_ERROR.to_owned());
            }

            report
        })
        .collect()
}

/// Builds the settled `{ "results": [...] }` output from captured progress snapshots.
///
/// Restores full finished reports from earlier non-truncated snapshots and marks
/// unfinished subagents as failed with `INTERRUPTED_REPORT_ERROR`.
pub fn interrupted_subagent_output(progress: &[Value]) -> Option<Value> {
    let snapshots: Vec<&Vec<Value>> = progress
        .iter()
        .filter_map(|item| item.get("results").and_then(Value::as_array))
        .collect();

    let last = snapshots.last()?;

    if last.is_empty() {
        return None;
    }

    let full_reports = collect_full_reports(&snapshots);
    let settled: Vec<Value> = last
        .iter()
        .map(|entry| settle_value(entry, &full_reports))
        .collect();

    Some(json!({ "results": settled }))
}

fn collect_full_reports(snapshots: &[&Vec<Value>]) -> HashMap<String, String> {
    let mut full = HashMap::new();

    for snapshot in snapshots {
        for item in *snapshot {
            let Some(obj) = item.as_object() else {
                continue;
            };

            let truncated = obj
                .get("report_truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            if truncated {
                continue;
            }

            let Some(agent_id) = obj.get("agent_id").and_then(Value::as_str) else {
                continue;
            };

            let Some(report) = obj
                .get("report")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
            else {
                continue;
            };

            full.insert(agent_id.to_owned(), report.to_owned());
        }
    }

    full
}

fn settle_value(entry: &Value, full_reports: &HashMap<String, String>) -> Value {
    let Some(source) = entry.as_object() else {
        return entry.clone();
    };

    let mut settled: Map<String, Value> = source.clone();
    settled.remove("activity");
    settled.remove("started_at");
    settled.remove("report_truncated");

    let status = settled.get("status").and_then(Value::as_str);

    if matches!(status, Some("queued" | "running")) {
        settled.insert("status".to_owned(), Value::String("failed".to_owned()));
        settled.insert(
            "error".to_owned(),
            Value::String(INTERRUPTED_REPORT_ERROR.to_owned()),
        );
        return Value::Object(settled);
    }

    if let Some(agent_id) = settled.get("agent_id").and_then(Value::as_str) {
        if let Some(full) = full_reports.get(agent_id) {
            settled.insert("report".to_owned(), Value::String(full.clone()));
        }
    }

    Value::Object(settled)
}
