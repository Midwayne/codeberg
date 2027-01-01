//! Read-only dataset and knowledge JSONL exports matching `GET /api/learning/export`.

use super::super::redact::redact_str;
use super::super::{LocalViewError, LocalViewResult};
use super::events::{
    effective_feedback, interaction_revisions, list_dataset_bucket, read_events, EXTRACTION_VERSION,
};
use super::export_dedup::same_task_family;
use super::export_records::{
    chat_records, embedding_records, preference_records, retrieval_records,
};
use super::knowledge::read_knowledge_findings_with_repos;
use super::review::proposed_files;
use codeberg_learning::knowledge::RepositoryVersion;
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

pub const EXPORT_TYPES: [&str; 6] = [
    "query-positive-negative",
    "openai-chat",
    "preference",
    "eval",
    "embedding",
    "knowledge",
];

/// Export approved records for `export_type`; reading never modifies disk state.
pub fn export_dataset(learning_root: &Path, export_type: &str) -> LocalViewResult<Vec<Value>> {
    if !EXPORT_TYPES.contains(&export_type) {
        return Err(LocalViewError::bad_request(format!(
            "type must be one of: {}",
            EXPORT_TYPES.join(", ")
        )));
    }

    if export_type == "knowledge" {
        return export_knowledge(learning_root);
    }

    let events = read_events(learning_root)?;
    let feedback = effective_feedback(&events);
    let revisions = interaction_revisions(&events);
    let held_out = list_dataset_bucket(learning_root, "eval")?;

    if export_type == "eval" {
        return Ok(active_split(held_out, &revisions));
    }

    let training = active_split(list_dataset_bucket(learning_root, "training")?, &revisions);
    let all_attempts = unique_attempts(&events);
    let attempts = approved_attempts(&all_attempts, &training, &held_out, &revisions, export_type);

    if export_type == "preference" {
        return Ok(preference_records(&attempts, &feedback));
    }

    let solved = solved_latest_attempts(&attempts, &feedback);

    match export_type {
        "openai-chat" => Ok(chat_records(&solved)),
        "query-positive-negative" => Ok(retrieval_records(&solved, &training, &revisions)),
        _ => Ok(embedding_records(
            &attempts, &feedback, &training, &revisions,
        )),
    }
}

/// Format an approved dataset export as NDJSON/JSONL with trailing newline when non-empty.
pub fn export_dataset_jsonl(learning_root: &Path, export_type: &str) -> LocalViewResult<String> {
    let records = export_dataset(learning_root, export_type)?;
    if records.is_empty() {
        return Ok(String::new());
    }

    let mut out = String::new();
    for record in records {
        let line = serde_json::to_string(&record)
            .map_err(|error| LocalViewError::unavailable(error.to_string()))?;
        out.push_str(&line);
        out.push('\n');
    }

    Ok(out)
}

fn export_knowledge(learning_root: &Path) -> LocalViewResult<Vec<Value>> {
    export_knowledge_with_repos(learning_root, None)
}

/// Export verified Knowledge artifacts with dreaming projection and optional commit freshness.
pub fn export_knowledge_with_repos(
    learning_root: &Path,
    repos: Option<&[RepositoryVersion]>,
) -> LocalViewResult<Vec<Value>> {
    let findings = read_knowledge_findings_with_repos(learning_root, repos)?;

    Ok(findings
        .fresh
        .into_iter()
        .map(|artifact| {
            json!({
                "schema_version": 1,
                "record_type": "knowledge_artifact",
                "id": artifact.id,
                "category": artifact.category,
                "title": redact_str(&artifact.title),
                "body": redact_str(&artifact.body),
                "status": artifact.status,
                "confidence": artifact.confidence,
                "source_interactions": artifact.source_interactions,
                "source_commits": artifact.source_commits,
                "updated_at": artifact.updated_at,
            })
        })
        .collect())
}

fn active_split(rows: Vec<Value>, revisions: &HashMap<String, String>) -> Vec<Value> {
    rows.into_iter()
        .filter(|row| {
            let source_id = row
                .get("source_interaction_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let source_rev = row.get("source_revision").and_then(Value::as_str);

            row.get("extraction_version").and_then(Value::as_u64) == Some(EXTRACTION_VERSION)
                && source_rev.is_some()
                && source_rev == revisions.get(source_id).map(String::as_str)
        })
        .collect()
}

fn unique_attempts(events: &[Value]) -> Vec<&Value> {
    let mut attempts: IndexMap<&str, &Value> = IndexMap::new();
    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("attempt_recorded") {
            continue;
        }
        if let Some(att) = event.get("attempt") {
            if let Some(id) = att.get("attempt_id").and_then(Value::as_str) {
                attempts.insert(id, att);
            }
        }
    }

    attempts.into_values().collect()
}

fn solved_latest_attempts<'a>(
    attempts: &[&'a Value],
    feedback: &HashMap<String, &Value>,
) -> Vec<&'a Value> {
    let mut latest_by_interaction: HashMap<&str, &str> = HashMap::new();
    for attempt in attempts {
        if let (Some(int_id), Some(att_id)) = (
            attempt.get("interaction_id").and_then(Value::as_str),
            attempt.get("attempt_id").and_then(Value::as_str),
        ) {
            latest_by_interaction.insert(int_id, att_id);
        }
    }

    attempts
        .iter()
        .copied()
        .filter(|attempt| {
            let int_id = attempt
                .get("interaction_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let att_id = attempt
                .get("attempt_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let query = attempt
                .get("user_query")
                .and_then(Value::as_str)
                .unwrap_or("");
            let answer = attempt.get("answer").and_then(Value::as_str).unwrap_or("");

            latest_by_interaction.get(int_id) == Some(&att_id)
                && feedback
                    .get(att_id)
                    .and_then(|fb| fb.get("label"))
                    .and_then(Value::as_str)
                    == Some("solved")
                && !query.trim().is_empty()
                && !answer.trim().is_empty()
        })
        .collect()
}

fn approved_attempts<'a>(
    all_attempts: &[&'a Value],
    training: &[Value],
    held_out: &[Value],
    revisions: &HashMap<String, String>,
    export_type: &str,
) -> Vec<&'a Value> {
    let required: &[&str] = match export_type {
        "openai-chat" => &["sft"],
        "preference" => &["preferences"],
        _ => &["retrieval", "hard_negatives", "hard_negative_candidates"],
    };

    all_attempts
        .iter()
        .copied()
        .filter(|attempt| {
            let int_id = attempt
                .get("interaction_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let expected_rev = revisions.get(int_id).map(String::as_str);

            let is_approved = training.iter().any(|row| {
                row.get("source_interaction_id").and_then(Value::as_str) == Some(int_id)
                    && row.get("source_revision").and_then(Value::as_str) == expected_rev
                    && row
                        .get("kind")
                        .and_then(Value::as_str)
                        .is_some_and(|kind| required.contains(&kind))
            });

            if !is_approved {
                return false;
            }

            let att_query = attempt
                .get("user_query")
                .and_then(Value::as_str)
                .unwrap_or("");
            let att_files: Vec<String> = attempt
                .get("evidence_used")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|hit| hit.get("path").and_then(Value::as_str).map(str::to_owned))
                .collect();

            !held_out.iter().any(|row| {
                let row_int = row.get("source_interaction_id").and_then(Value::as_str);
                let row_query = row.get("query").and_then(Value::as_str).unwrap_or("");
                row_int == Some(int_id)
                    || same_task_family(row_query, &proposed_files(row), att_query, &att_files)
            })
        })
        .collect()
}
