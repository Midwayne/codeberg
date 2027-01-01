//! Streaming-tool salvage registry for interrupted runs.
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const INTERRUPTED_REPORT_ERROR: &str = "Interrupted before it finished.";
const SUBAGENT_TOOLS: &[&str] = &["run_subagents", "message_subagent"];

/// Builds the result a streaming tool retains when its run is interrupted,
/// or `None` when the call should be closed with a generic interruption error.
pub(crate) fn interrupted_output(tool_name: &str, progress: &[Value]) -> Option<Value> {
    if progress.is_empty() {
        return None;
    }

    if SUBAGENT_TOOLS.contains(&tool_name) {
        return salvage_subagents(progress);
    }

    None
}

fn salvage_subagents(progress: &[Value]) -> Option<Value> {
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
        .map(|report| settle_report(report, &full_reports))
        .collect();

    Some(json!({ "results": settled }))
}

fn collect_full_reports(snapshots: &[&Vec<Value>]) -> HashMap<String, String> {
    let mut full = HashMap::new();

    for snapshot in snapshots {
        for item in *snapshot {
            let Some(object) = item.as_object() else {
                continue;
            };

            let truncated = object
                .get("report_truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if truncated {
                continue;
            }

            let Some(agent_id) = object.get("agent_id").and_then(Value::as_str) else {
                continue;
            };
            let Some(report) = object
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

fn settle_report(report: &Value, full_reports: &HashMap<String, String>) -> Value {
    let Some(source) = report.as_object() else {
        return report.clone();
    };

    let mut settled: Map<String, Value> = source.clone();
    settled.remove("activity");
    settled.remove("started_at");
    settled.remove("report_truncated");

    let status = settled.get("status").and_then(Value::as_str);
    if matches!(status, Some("queued" | "running")) {
        settled.insert("status".into(), Value::String("failed".into()));
        settled.insert(
            "error".into(),
            Value::String(INTERRUPTED_REPORT_ERROR.into()),
        );

        return Value::Object(settled);
    }

    if let Some(agent_id) = settled.get("agent_id").and_then(Value::as_str) {
        if let Some(full) = full_reports.get(agent_id) {
            settled.insert("report".into(), Value::String(full.clone()));
        }
    }

    Value::Object(settled)
}
