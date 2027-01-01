//! Read-only conversation feedback and automatic evaluation report views (Learning domain).

use super::super::io::{
    is_valid_session_id, open_dir_nofollow, open_sub_dir_nofollow, read_bounded_in,
    DEFAULT_JSON_LIMIT,
};
use super::super::redact::redact_str;
use super::super::{LocalViewError, LocalViewResult};
use super::events::{effective_feedback, is_valid_hex_id, read_events};
use super::status::list_jobs;
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// Read effective feedback ratings for a conversation or single message (`GET /api/learning/feedback`).
pub fn read_conversation_feedback(
    learning_root: &Path,
    conversation_id: &str,
    message_id: Option<&str>,
) -> LocalViewResult<Value> {
    if !is_valid_session_id(conversation_id) || message_id == Some("") {
        return Err(LocalViewError::bad_request("invalid attempt"));
    }

    let events = read_events(learning_root)?;
    let current = effective_feedback(&events);

    let mut attempts_by_id: IndexMap<String, &Value> = IndexMap::new();
    for event in &events {
        if event.get("type").and_then(Value::as_str) == Some("attempt_recorded") {
            if let Some(attempt) = event.get("attempt") {
                if let Some(id) = attempt.get("attempt_id").and_then(Value::as_str) {
                    attempts_by_id.insert(id.to_owned(), attempt);
                }
            }
        }
    }

    let mut latest_per_message: IndexMap<String, &Value> = IndexMap::new();
    for attempt in attempts_by_id.values() {
        let conv = attempt
            .get("conversation_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        if conv != conversation_id {
            continue;
        }
        if let Some(msg_id) = attempt.get("assistant_message_id").and_then(Value::as_str) {
            latest_per_message.insert(msg_id.to_owned(), *attempt);
        }
    }

    let mut ratings = serde_json::Map::new();
    for (msg_id, attempt) in latest_per_message {
        let Some(att_id) = attempt.get("attempt_id").and_then(Value::as_str) else {
            continue;
        };
        if let Some(fb) = current.get(att_id) {
            ratings.insert(msg_id, (*fb).clone());
        }
    }

    match message_id {
        Some(target) => Ok(ratings.remove(target).unwrap_or(Value::Null)),
        None => Ok(Value::Object(ratings)),
    }
}

/// Read automatic evaluation reports and evaluation jobs (`GET /api/learning/evaluations`).
pub fn read_evaluations_dashboard(learning_root: &Path) -> LocalViewResult<Value> {
    let mut reports = list_evaluation_reports(learning_root);
    reports.truncate(50);

    let pending = list_jobs(learning_root, "pending")?;
    let processing = list_jobs(learning_root, "processing")?;
    let failed = list_jobs(learning_root, "failed")?;

    let jobs: Vec<Value> = pending
        .into_iter()
        .chain(processing)
        .chain(failed)
        .filter(|job| job.get("type").and_then(Value::as_str) == Some("evaluate_output"))
        .map(|mut job| {
            if let Some(obj) = job.as_object_mut() {
                if let Some(err) = obj.get("last_error").and_then(Value::as_str) {
                    obj.insert("last_error".to_owned(), Value::String(redact_str(err)));
                }
            }
            job
        })
        .collect();

    Ok(json!({
        "reports": reports,
        "jobs": jobs,
    }))
}

/// Read one automatic evaluation report (`GET /api/learning/evaluations/:id`).
pub fn read_evaluation_report(learning_root: &Path, id: &str) -> LocalViewResult<Option<Value>> {
    if !is_valid_hex_id(id, "evaluation-") {
        return Err(LocalViewError::bad_request("invalid evaluation id"));
    }

    let Ok(eval_dir) = open_dir_nofollow(&learning_root.join("evaluations")) else {
        return Ok(None);
    };
    let Ok(reports_dir) = open_sub_dir_nofollow(&eval_dir, "reports") else {
        return Ok(None);
    };
    let Ok(Some(bytes)) = read_bounded_in(&reports_dir, &format!("{id}.json"), DEFAULT_JSON_LIMIT)
    else {
        return Ok(None);
    };

    let report: Value = serde_json::from_slice(&bytes).map_err(|error| {
        LocalViewError::unavailable(format!("Invalid evaluation report: {error}"))
    })?;

    Ok(Some(with_self_grading(report)))
}

fn list_evaluation_reports(learning_root: &Path) -> Vec<Value> {
    let dir_path = learning_root.join("evaluations").join("reports");
    let Ok(dir) = open_dir_nofollow(&dir_path) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&dir_path) else {
        return Vec::new();
    };

    let mut reports: Vec<Value> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| {
            name.strip_suffix(".json")
                .is_some_and(|id| is_valid_hex_id(id, "evaluation-"))
        })
        .filter_map(|name| {
            read_bounded_in(&dir, &name, DEFAULT_JSON_LIMIT)
                .ok()
                .flatten()
        })
        .filter_map(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .map(with_self_grading)
        .collect();

    reports.sort_by(|left, right| {
        let a_ts = left.get("updated_at").and_then(Value::as_str).unwrap_or("");
        let b_ts = right
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or("");
        let a_id = left.get("id").and_then(Value::as_str).unwrap_or("");
        let b_id = right.get("id").and_then(Value::as_str).unwrap_or("");
        b_ts.cmp(a_ts).then_with(|| b_id.cmp(a_id))
    });

    reports
}

fn with_self_grading(mut report: Value) -> Value {
    let candidate = report
        .pointer("/configuration/candidate/model")
        .and_then(Value::as_str);
    let judge = report
        .pointer("/configuration/judge/model")
        .and_then(Value::as_str);

    if candidate.is_some() && candidate == judge {
        if let Some(obj) = report.as_object_mut() {
            obj.insert("self_graded".to_owned(), Value::Bool(true));
        }
    }

    report
}
