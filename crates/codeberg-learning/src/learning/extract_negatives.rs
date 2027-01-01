//! Hard-negative and negative-candidate extraction helpers matching `retrieval/negatives.ts`.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use super::extract_util::unique_hits;
use super::types::{AttemptRecord, FeedbackRecord, RetrievedResult};

pub(super) fn extract_negative_payloads(
    attempts: &[AttemptRecord],
    grades: &HashMap<String, FeedbackRecord>,
    final_attempt: Option<&AttemptRecord>,
    trajectory: &[Value],
    positives: &[RetrievedResult],
    retrieved: &[RetrievedResult],
) -> (Option<Value>, Option<Value>) {
    let Some(final_att) = final_attempt else {
        return (None, None);
    };

    if positives.is_empty() {
        return (None, None);
    }

    let rejected_paths = corrected_paths(attempts);
    let explicitly_wrong = rejected_hits(attempts, grades, positives);
    let possible_wrong = unique_hits(
        retrieved
            .iter()
            .filter(|hit| {
                let Some(path) = hit.path.as_deref() else {
                    return false;
                };

                rejected_paths.contains(path)
                    && !positives.iter().any(|p| p.path.as_deref() == Some(path))
                    && !explicitly_wrong
                        .iter()
                        .any(|n| n.path.as_deref() == Some(path))
            })
            .cloned()
            .collect(),
    );

    let failed_traj: Vec<&Value> = trajectory
        .iter()
        .filter(|entry| {
            entry.get("attempt_id").and_then(Value::as_str) != Some(&final_att.attempt_id)
        })
        .collect();
    let successful_traj = trajectory
        .iter()
        .find(|entry| {
            entry.get("attempt_id").and_then(Value::as_str) == Some(&final_att.attempt_id)
        })
        .cloned();

    let hard_neg = (!explicitly_wrong.is_empty()).then(|| {
        json!({
            "positive": positives,
            "hard_negatives": explicitly_wrong,
            "reason_negative": "rated_rejection_naming_file",
            "failed_trajectory": failed_traj,
            "successful_trajectory": successful_traj,
        })
    });

    let candidates = (!possible_wrong.is_empty()).then(|| {
        json!({
            "positive": positives,
            "proposed_negatives": possible_wrong,
            "reason_negative": "unjudged_user_steering",
            "failed_trajectory": failed_traj,
            "successful_trajectory": successful_traj,
        })
    });

    (hard_neg, candidates)
}

fn rejected_hits(
    attempts: &[AttemptRecord],
    grades: &HashMap<String, FeedbackRecord>,
    positives: &[RetrievedResult],
) -> Vec<RetrievedResult> {
    let mut hits = Vec::new();

    for attempt in attempts {
        let Some(grade) = grades.get(&attempt.attempt_id) else {
            continue;
        };
        let Some(reason) = grade.reason.as_deref() else {
            continue;
        };

        if grade.rating >= 2 {
            continue;
        }

        for hit in &attempt.retrieved_results {
            let Some(path) = hit.path.as_deref() else {
                continue;
            };

            if explicitly_rejects_file(reason, path)
                && !positives.iter().any(|p| p.path.as_deref() == Some(path))
            {
                hits.push(hit.clone());
            }
        }
    }

    unique_hits(hits)
}

fn corrected_paths(attempts: &[AttemptRecord]) -> HashSet<String> {
    let mut paths = HashSet::new();

    for pair in attempts.windows(2) {
        let query = pair[1].user_query.trim().to_ascii_lowercase();
        let is_correction = [
            "no",
            "wrong",
            "that's not",
            "that's only",
            "that's just",
            "that is not",
            "that is only",
            "that is just",
        ]
        .iter()
        .any(|prefix| {
            query.strip_prefix(prefix).is_some_and(|rest| {
                rest.is_empty() || !rest.chars().next().is_some_and(char::is_alphanumeric)
            })
        });

        if !is_correction {
            continue;
        }

        for hit in &pair[0].evidence_used {
            if let Some(ref path) = hit.path {
                paths.insert(path.clone());
            }
        }
    }

    paths
}

fn explicitly_rejects_file(reason: &str, path: &str) -> bool {
    let lower_reason = reason.to_ascii_lowercase();
    let lower_path = path.to_ascii_lowercase();

    let Some((_, after)) = lower_reason.split_once(&lower_path) else {
        return false;
    };

    let window: String = after.chars().take(100).collect();

    [
        "is not",
        "isn't",
        "not the",
        "not where",
        "only",
        "just",
        "wrong file",
        "incorrect file",
    ]
    .iter()
    .any(|phrase| window.contains(phrase))
}
