//! Shared utility helpers for dataset trajectory extraction.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use serde_json::{json, Value};

use super::dataset_types::RepositoryRef;
use super::types::{AttemptRecord, FeedbackRecord, RetrievedResult, ToolInvocation};

pub(super) fn unique_hits(hits: Vec<RetrievedResult>) -> Vec<RetrievedResult> {
    let mut order: Vec<String> = Vec::new();
    let mut by_file: HashMap<String, RetrievedResult> = HashMap::new();

    for hit in hits {
        let key = format!(
            "{}:{}",
            hit.repo.as_deref().unwrap_or(""),
            hit.path.as_deref().or(hit.symbol.as_deref()).unwrap_or(""),
        );

        match by_file.get(&key) {
            None => {
                order.push(key.clone());
                by_file.insert(key, hit);
            }
            Some(prev) if hit.symbol.is_some() && prev.symbol.is_none() => {
                by_file.insert(key, hit);
            }
            Some(_) => {}
        }
    }

    order
        .into_iter()
        .filter_map(|k| by_file.remove(&k))
        .collect()
}

pub(super) fn unique_strings(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for item in values {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }

    out
}

pub(super) fn recorded_trajectory(
    attempts: &[AttemptRecord],
    grades: &HashMap<String, FeedbackRecord>,
) -> Vec<Value> {
    attempts
        .iter()
        .map(|att| {
            json!({
                "attempt_id": att.attempt_id,
                "user_query": att.user_query,
                "answer": att.answer,
                "steps": att.trajectory.as_deref().unwrap_or(&[]),
                "tools": att.tools_invoked,
                "feedback": grades.get(&att.attempt_id),
            })
        })
        .collect()
}

pub(super) fn verification_tool(attempts: &[AttemptRecord]) -> Option<&ToolInvocation> {
    attempts
        .iter()
        .flat_map(|a| a.tools_invoked.iter())
        .find(|t| {
            let lower = t.name.to_ascii_lowercase();
            t.output.is_some()
                && [
                    "test",
                    "compile",
                    "build",
                    "benchmark",
                    "static_analysis",
                    "static-analysis",
                ]
                .iter()
                .any(|needle| lower.contains(needle))
        })
}

pub(super) fn is_retrieval_task(attempt: &AttemptRecord) -> bool {
    let lower = attempt.user_query.to_ascii_lowercase();
    let keyword_hit = [
        "where",
        "which",
        "who",
        "trace",
        "find",
        "locate",
        "originat",
        "implement",
        "produce",
        "consume",
        "depend",
        "call",
        "defined",
        "architecture",
        "service",
        "repository",
        "repo",
        "field",
        "topic",
        "flow",
    ]
    .iter()
    .any(|word| lower.contains(word));

    keyword_hit
        || attempt.tools_invoked.iter().any(|t| {
            let name = t.name.to_ascii_lowercase();
            [
                "search",
                "grep",
                "symbol",
                "reference",
                "open_file",
                "read_file",
            ]
            .iter()
            .any(|needle| name.contains(needle))
        })
}

pub(super) fn is_open_tool(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("open") || lower.contains("read_file")
}

pub(super) fn unique_repositories(attempts: &[AttemptRecord]) -> Vec<RepositoryRef> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();

    for att in attempts {
        for repo in &att.repositories {
            let name = Path::new(&repo.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&repo.path)
                .to_owned();
            let item = RepositoryRef {
                name,
                branch: repo.branch.clone(),
                commit: repo.commit.clone(),
            };
            let key = serde_json::to_string(&item).unwrap_or_default();

            if seen.insert(key) {
                out.push(item);
            }
        }
    }

    out
}
