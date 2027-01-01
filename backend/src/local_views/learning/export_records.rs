use super::super::redact::redact_str;
use super::export_dedup::{approved_negatives, starts_with_correction};
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub(super) fn chat_records(solved: &[&Value]) -> Vec<Value> {
    solved
        .iter()
        .filter(|attempt| {
            let has_parent = attempt
                .get("parent_interaction_id")
                .is_some_and(|v| !v.is_null() && v.as_str() != Some(""));
            let query = attempt
                .get("user_query")
                .and_then(Value::as_str)
                .unwrap_or("");

            !has_parent && !starts_with_correction(query)
        })
        .map(|attempt| {
            let query = attempt
                .get("user_query")
                .and_then(Value::as_str)
                .unwrap_or("");
            let answer = attempt.get("answer").and_then(Value::as_str).unwrap_or("");

            json!({
                "messages": [
                    { "role": "user", "content": redact_str(query) },
                    { "role": "assistant", "content": redact_str(answer) },
                ]
            })
        })
        .collect()
}

pub(super) fn preference_records(
    attempts: &[&Value],
    feedback: &HashMap<String, &Value>,
) -> Vec<Value> {
    let mut by_prompt: IndexMap<String, Vec<&Value>> = IndexMap::new();
    for attempt in attempts {
        let att_id = attempt
            .get("attempt_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let answer = attempt.get("answer").and_then(Value::as_str).unwrap_or("");
        if !feedback.contains_key(att_id) || answer.trim().is_empty() {
            continue;
        }
        let key = format!(
            "{}\0{}",
            attempt
                .get("interaction_id")
                .and_then(Value::as_str)
                .unwrap_or(""),
            attempt
                .get("user_query")
                .and_then(Value::as_str)
                .unwrap_or("")
        );
        by_prompt.entry(key).or_default().push(*attempt);
    }

    let mut rows = Vec::new();
    for group in by_prompt.values() {
        let chosen = group.iter().copied().find(|att| {
            let id = att.get("attempt_id").and_then(Value::as_str).unwrap_or("");
            feedback
                .get(id)
                .and_then(|f| f.get("label"))
                .and_then(Value::as_str)
                == Some("solved")
        });
        let Some(chosen) = chosen else {
            continue;
        };
        let chosen_answer = chosen.get("answer").and_then(Value::as_str).unwrap_or("");

        let rejected = group.iter().copied().find(|att| {
            let id = att.get("attempt_id").and_then(Value::as_str).unwrap_or("");
            let rating = feedback
                .get(id)
                .and_then(|f| f.get("rating"))
                .and_then(Value::as_i64)
                .unwrap_or(3);
            let ans = att.get("answer").and_then(Value::as_str).unwrap_or("");
            rating < 2 && ans != chosen_answer
        });
        let Some(rejected) = rejected else {
            continue;
        };

        let query = chosen
            .get("user_query")
            .and_then(Value::as_str)
            .unwrap_or("");
        let rejected_answer = rejected.get("answer").and_then(Value::as_str).unwrap_or("");

        rows.push(json!({
            "prompt": [{ "role": "user", "content": redact_str(query) }],
            "chosen": [{ "role": "assistant", "content": redact_str(chosen_answer) }],
            "rejected": [{ "role": "assistant", "content": redact_str(rejected_answer) }],
        }));
    }

    rows
}

pub(super) fn retrieval_records(
    solved: &[&Value],
    training: &[Value],
    revisions: &HashMap<String, String>,
) -> Vec<Value> {
    let mut out = Vec::new();
    for attempt in solved {
        let evidence = attempt
            .get("evidence_used")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        let positive = dedup_strings(evidence.iter().filter_map(document_text));
        if positive.is_empty() {
            continue;
        }

        let positive_set: HashSet<&str> = positive.iter().map(String::as_str).collect();
        let used: HashSet<String> = evidence.iter().map(result_key).collect();
        let int_id = attempt
            .get("interaction_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let verified_neg =
            approved_negatives(training, int_id, revisions.get(int_id).map(String::as_str));

        let retrieved = attempt
            .get("retrieved_results")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        let negative = dedup_strings(
            retrieved
                .iter()
                .filter(|hit| {
                    hit.get("path")
                        .and_then(Value::as_str)
                        .is_some_and(|p| verified_neg.contains(p))
                        && !used.contains(&result_key(hit))
                })
                .filter_map(document_text)
                .filter(|text| !positive_set.contains(text.as_str())),
        );

        out.push(json!({
            "query": redact_str(attempt.get("user_query").and_then(Value::as_str).unwrap_or("")),
            "positive": positive,
            "negative": negative,
        }));
    }

    out
}

pub(super) fn embedding_records(
    attempts: &[&Value],
    feedback: &HashMap<String, &Value>,
    training: &[Value],
    revisions: &HashMap<String, String>,
) -> Vec<Value> {
    attempts
        .iter()
        .filter(|att| {
            let id = att.get("attempt_id").and_then(Value::as_str).unwrap_or("");
            let rating = feedback
                .get(id)
                .and_then(|f| f.get("rating"))
                .and_then(Value::as_i64);
            let has_evidence = att
                .get("evidence_used")
                .and_then(Value::as_array)
                .is_some_and(|arr| !arr.is_empty());
            rating == Some(3) && has_evidence
        })
        .map(|att| {
            let int_id = att
                .get("interaction_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let verified_neg =
                approved_negatives(training, int_id, revisions.get(int_id).map(String::as_str));
            let evidence = att
                .get("evidence_used")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let positive: HashSet<String> = evidence.iter().map(result_key).collect();
            let hard_negatives: Vec<Value> = att
                .get("retrieved_results")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|hit| {
                    hit.get("path")
                        .and_then(Value::as_str)
                        .is_some_and(|p| verified_neg.contains(p))
                        && !positive.contains(&result_key(hit))
                })
                .cloned()
                .collect();

            json!({
                "interaction_id": int_id,
                "query": att.get("user_query").cloned().unwrap_or(Value::Null),
                "positive_chunks": evidence,
                "hard_negative_chunks": hard_negatives,
            })
        })
        .collect()
}

fn document_text(hit: &Value) -> Option<String> {
    let snippet = hit.get("snippet").and_then(Value::as_str)?.trim();
    if snippet.is_empty() {
        return None;
    }

    let parts: Vec<&str> = ["repo", "path", "symbol", "snippet"]
        .into_iter()
        .filter_map(|k| hit.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()))
        .collect();

    Some(redact_str(&parts.join("\n")))
}

fn result_key(hit: &Value) -> String {
    format!(
        "{}:{}:{}:{}",
        hit.get("repo").and_then(Value::as_str).unwrap_or(""),
        hit.get("path").and_then(Value::as_str).unwrap_or(""),
        hit.get("symbol").and_then(Value::as_str).unwrap_or(""),
        hit.get("start_line")
            .map(Value::to_string)
            .unwrap_or_default()
    )
}

fn dedup_strings(iter: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in iter {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}
