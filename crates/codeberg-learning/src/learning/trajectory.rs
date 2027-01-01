//! Trajectory extraction from saved UI assistant messages into structured attempt fields.

use std::collections::BTreeSet;

use serde_json::Value;

use super::redact::{redact_secrets, redact_str};
use super::trajectory_results::{collect_input, collect_results, is_search_tool};
use super::types::{RetrievedResult, ToolInvocation, TrajectoryStep};

/// Extracted trajectory summary for one assistant message.
pub(super) struct ExtractedTrajectory {
    pub answer: String,
    pub search_queries: Vec<String>,
    pub retrieved_results: Vec<RetrievedResult>,
    pub files_inspected: Vec<String>,
    pub symbols_inspected: Vec<String>,
    pub tools_invoked: Vec<ToolInvocation>,
    pub evidence_used: Vec<RetrievedResult>,
    pub steps: Vec<TrajectoryStep>,
}

/// Extracts answer text, tool calls, retrieved results, and answer-referenced evidence.
pub(super) fn extract_trajectory(message: &Value) -> ExtractedTrajectory {
    let parts = message
        .get("parts")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let answer = parts
        .iter()
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n");

    let mut search_queries = BTreeSet::new();
    let mut files = BTreeSet::new();
    let mut symbols = BTreeSet::new();
    let mut tools_invoked = Vec::new();
    let mut retrieved_results = Vec::new();
    let mut steps = Vec::new();
    let mut last_query: Option<String> = None;

    for part in parts {
        let Some(invocation) = parse_tool_invocation(part) else {
            continue;
        };

        let is_search = is_search_tool(&invocation.name);
        collect_input(
            &invocation.name,
            invocation.input.as_ref(),
            &mut search_queries,
            &mut files,
            &mut symbols,
            &mut last_query,
        );

        steps.push(TrajectoryStep {
            kind: "tool_call".to_owned(),
            text: None,
            tool: Some(invocation.name.clone()),
            tool_call_id: invocation.tool_call_id.clone(),
            payload: invocation.input.clone(),
            timestamp: invocation.timestamp.clone(),
        });

        if invocation.output.is_some() {
            steps.push(TrajectoryStep {
                kind: "observation".to_owned(),
                text: None,
                tool: Some(invocation.name.clone()),
                tool_call_id: invocation.tool_call_id.clone(),
                payload: invocation.output.clone(),
                timestamp: invocation.timestamp.clone(),
            });

            collect_results(
                &invocation.name,
                invocation.output.as_ref(),
                is_search.then_some(last_query.as_deref()).flatten(),
                invocation.tool_call_id.as_deref(),
                &mut retrieved_results,
                &mut files,
                &mut symbols,
            );
        }

        tools_invoked.push(invocation);
    }

    let evidence_used: Vec<RetrievedResult> = retrieved_results
        .iter()
        .filter(|hit| {
            let path_hit = hit.path.as_deref().is_some_and(|p| answer.contains(p));
            let symbol_hit = hit.symbol.as_deref().is_some_and(|s| answer.contains(s));
            path_hit || symbol_hit
        })
        .cloned()
        .collect();

    steps.push(TrajectoryStep {
        kind: "answer".to_owned(),
        text: Some(redact_str(&answer)),
        tool: None,
        tool_call_id: None,
        payload: None,
        timestamp: None,
    });

    ExtractedTrajectory {
        answer,
        search_queries: search_queries.into_iter().collect(),
        retrieved_results,
        files_inspected: files.into_iter().collect(),
        symbols_inspected: symbols.into_iter().collect(),
        tools_invoked,
        evidence_used,
        steps,
    }
}

fn parse_tool_invocation(part: &Value) -> Option<ToolInvocation> {
    let kind = part.get("type").and_then(Value::as_str)?;

    if kind != "dynamic-tool" && !kind.starts_with("tool-") {
        return None;
    }

    let name = part
        .get("toolName")
        .and_then(Value::as_str)
        .or_else(|| kind.strip_prefix("tool-"))
        .unwrap_or("unknown")
        .to_owned();

    Some(ToolInvocation {
        name,
        tool_call_id: part
            .get("toolCallId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        input: part.get("input").map(redact_secrets),
        output: part.get("output").map(redact_secrets),
        timestamp: part
            .get("timestamp")
            .and_then(Value::as_str)
            .map(str::to_owned),
        duration_ms: None,
        state: part.get("state").and_then(Value::as_str).map(str::to_owned),
    })
}
