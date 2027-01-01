//! Read-only Learning dataset review dashboard and candidate inspection.

use super::super::{LocalViewError, LocalViewResult};
use super::events::{
    interaction_revisions, is_valid_hex_id, list_dataset_bucket, read_events, EXTRACTION_VERSION,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct ReviewDashboard {
    pub stats: ReviewStats,
    pub candidates: Vec<ReviewCandidate>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewStats {
    pub total: usize,
    pub ready: usize,
    pub training: usize,
    pub eval: usize,
    pub dismissed: usize,
    pub stale: usize,
    pub by_kind: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewCandidate {
    pub id: String,
    pub kind: String,
    pub query: String,
    pub extracted_at: String,
    pub state: &'static str,
    pub eligible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<Value>,
    pub repositories: Vec<String>,
    pub answer_preview: String,
    pub proposed_files: Vec<String>,
}

/// Read Learning dataset review dashboard (`GET /api/learning/review`).
pub fn read_review_dashboard(learning_root: &Path) -> LocalViewResult<ReviewDashboard> {
    let candidates = list_dataset_bucket(learning_root, "candidates")?;
    let training = list_dataset_bucket(learning_root, "training")?;
    let eval_rows = list_dataset_bucket(learning_root, "eval")?;
    let dismissed = list_dataset_bucket(learning_root, "dismissed")?;
    let events = read_events(learning_root)?;

    let revisions = interaction_revisions(&events);
    let training_ids = extract_ids(&training);
    let eval_ids = extract_ids(&eval_rows);
    let dismissed_ids = extract_ids(&dismissed);

    let mut summary: Vec<ReviewCandidate> = candidates
        .iter()
        .map(|row| summarize_candidate(row, &revisions, &training_ids, &eval_ids, &dismissed_ids))
        .collect();

    summary.sort_by(|left, right| right.extracted_at.cmp(&left.extracted_at));

    let stats = tally_review_stats(&summary);

    Ok(ReviewDashboard {
        stats,
        candidates: summary,
    })
}

/// Read one candidate example (`GET /api/learning/review/:id`).
pub fn read_review_candidate(learning_root: &Path, id: &str) -> LocalViewResult<Option<Value>> {
    if !is_valid_hex_id(id, "example-") {
        return Err(LocalViewError::bad_request("invalid example id"));
    }

    let candidates = list_dataset_bucket(learning_root, "candidates")?;
    Ok(candidates
        .into_iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id)))
}

pub(super) fn proposed_files(row: &Value) -> Vec<String> {
    let Some(payload) = row.get("payload").and_then(Value::as_object) else {
        return Vec::new();
    };

    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for key in [
        "proposed_evidence",
        "positive",
        "proposed_negatives",
        "hard_negatives",
    ] {
        for hit in payload
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(path) = hit.get("path").and_then(Value::as_str) {
                if seen.insert(path.to_owned()) {
                    out.push(path.to_owned());
                }
            }
        }
    }

    if let Some(files) = payload
        .get("verifier")
        .and_then(|v| v.get("proposed_files"))
        .and_then(Value::as_array)
    {
        for path in files.iter().filter_map(Value::as_str) {
            if seen.insert(path.to_owned()) {
                out.push(path.to_owned());
            }
        }
    }

    out
}

fn tally_review_stats(summary: &[ReviewCandidate]) -> ReviewStats {
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut ready = 0usize;
    let mut training = 0usize;
    let mut eval = 0usize;
    let mut dismissed = 0usize;
    let mut stale = 0usize;

    for candidate in summary {
        match candidate.state {
            "ready" => {
                ready += 1;
                *by_kind.entry(candidate.kind.clone()).or_insert(0) += 1;
            }
            "training" => training += 1,
            "eval" => eval += 1,
            "dismissed" => dismissed += 1,
            _ => stale += 1,
        }
    }

    ReviewStats {
        total: summary.len(),
        ready,
        training,
        eval,
        dismissed,
        stale,
        by_kind,
    }
}

fn summarize_candidate(
    row: &Value,
    revisions: &HashMap<String, String>,
    training_ids: &HashSet<String>,
    eval_ids: &HashSet<String>,
    dismissed_ids: &HashSet<String>,
) -> ReviewCandidate {
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let source_id = row
        .get("source_interaction_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let source_rev = row.get("source_revision").and_then(Value::as_str);

    let eligible = row.get("extraction_version").and_then(Value::as_u64)
        == Some(EXTRACTION_VERSION)
        && source_rev.is_some()
        && source_rev == revisions.get(source_id).map(String::as_str);

    let state = if !eligible {
        "stale"
    } else if training_ids.contains(&id) {
        "training"
    } else if eval_ids.contains(&id) {
        "eval"
    } else if dismissed_ids.contains(&id) {
        "dismissed"
    } else {
        "ready"
    };

    let feedback = row
        .get("feedback")
        .and_then(Value::as_array)
        .and_then(|arr| arr.last())
        .map(|entry| {
            let mut obj = serde_json::Map::new();
            if let Some(label) = entry.get("label") {
                obj.insert("label".to_owned(), label.clone());
            }
            if let Some(reason) = entry.get("reason") {
                obj.insert("reason".to_owned(), reason.clone());
            }
            Value::Object(obj)
        });

    let repositories = row
        .get("repositories")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|repo| repo.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect();

    ReviewCandidate {
        id,
        kind: row
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        query: row
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        extracted_at: row
            .get("extracted_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        state,
        eligible,
        feedback,
        repositories,
        answer_preview: answer_for(row).chars().take(240).collect(),
        proposed_files: proposed_files(row),
    }
}

fn answer_for(row: &Value) -> &str {
    let Some(payload) = row.get("payload").and_then(Value::as_object) else {
        return "";
    };

    if let Some(answer) = payload.get("answer").and_then(Value::as_str) {
        return answer;
    }

    if let Some(chosen) = payload.get("chosen").and_then(Value::as_str) {
        return chosen;
    }

    payload
        .get("successful_trajectory")
        .or_else(|| payload.get("trajectory"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.last())
        .and_then(|step| step.get("answer"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn extract_ids(rows: &[Value]) -> HashSet<String> {
    rows.iter()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect()
}
