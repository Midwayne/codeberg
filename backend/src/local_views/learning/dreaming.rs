//! Read-only dreaming consolidation reports and queue status (Knowledge domain).

use super::super::io::{
    open_dir_nofollow, open_sub_dir_nofollow, read_bounded_in, DEFAULT_JSON_LIMIT,
};
use super::super::redact::redact_str;
use super::super::{LocalViewError, LocalViewResult};
use super::read_learning_settings;
use super::status::list_jobs;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// Read dreaming consolidation proposals and queue jobs (`GET /api/learning/dreaming`).
pub fn read_dreaming_dashboard(learning_root: &Path) -> LocalViewResult<Value> {
    let settings = read_learning_settings(learning_root)?.settings;
    let reports = list_dreaming_reports(learning_root);

    let pending = list_jobs(learning_root, "pending")?;
    let processing = list_jobs(learning_root, "processing")?;
    let failed = list_jobs(learning_root, "failed")?;

    let latest = reports
        .first()
        .and_then(|r| r.get("created_at"))
        .and_then(Value::as_str)
        .unwrap_or("");

    let mut jobs: Vec<Value> = pending
        .into_iter()
        .chain(processing)
        .chain(failed.into_iter().filter(|job| {
            job.get("updated_at")
                .and_then(Value::as_str)
                .is_some_and(|ts| ts > latest)
        }))
        .filter(|job| job.get("type").and_then(Value::as_str) == Some("consolidate_knowledge"))
        .collect();

    jobs.sort_by(|left, right| {
        let a = left.get("created_at").and_then(Value::as_str).unwrap_or("");
        let b = right
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or("");
        b.cmp(a)
    });

    let job_summaries: Vec<Value> = jobs
        .into_iter()
        .take(5)
        .map(|job| {
            json!({
                "job_id": job.get("job_id").cloned().unwrap_or(Value::Null),
                "interaction_id": job.get("interaction_id").cloned().unwrap_or(Value::Null),
                "status": job.get("status").cloned().unwrap_or(Value::Null),
                "last_error": job.get("last_error").and_then(Value::as_str).map(redact_str),
                "next_attempt_at": job.get("next_attempt_at").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();

    let report_summaries: Vec<Value> = reports
        .into_iter()
        .take(20)
        .map(summarize_dreaming_report)
        .collect();

    Ok(json!({
        "reports": report_summaries,
        "jobs": job_summaries,
        "canGenerate": settings.enabled && settings.knowledge,
    }))
}

/// Read one dreaming report by ID (`GET /api/learning/dreaming/:id`).
pub fn read_dreaming_report(learning_root: &Path, id: &str) -> LocalViewResult<Option<Value>> {
    if !is_valid_dreaming_id(id) {
        return Err(LocalViewError::bad_request("invalid dreaming report id"));
    }

    Ok(load_dreaming_report(learning_root, id))
}

fn list_dreaming_reports(learning_root: &Path) -> Vec<Value> {
    let dir_path = learning_root.join("dreaming");
    let Ok(entries) = fs::read_dir(&dir_path) else {
        return Vec::new();
    };

    let mut reports: Vec<Value> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(".json").map(str::to_owned))
        .filter(|id| is_valid_dreaming_id(id))
        .filter_map(|id| load_dreaming_report(learning_root, &id))
        .collect();

    reports.sort_by(|left, right| {
        let a_ts = left.get("created_at").and_then(Value::as_str).unwrap_or("");
        let b_ts = right
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or("");
        let a_id = left.get("id").and_then(Value::as_str).unwrap_or("");
        let b_id = right.get("id").and_then(Value::as_str).unwrap_or("");
        b_ts.cmp(a_ts).then_with(|| b_id.cmp(a_id))
    });

    reports
}

fn load_dreaming_report(learning_root: &Path, id: &str) -> Option<Value> {
    let dir = open_dir_nofollow(&learning_root.join("dreaming")).ok()?;
    let bytes = read_bounded_in(&dir, &format!("{id}.json"), DEFAULT_JSON_LIMIT).ok()??;
    let mut report: Value = serde_json::from_slice(&bytes).ok()?;

    if let Some((status, decisions)) = latest_dreaming_receipt(learning_root, &dir, id, &report) {
        if let Some(obj) = report.as_object_mut() {
            obj.insert("status".to_owned(), Value::String(status));
            obj.insert("decisions".to_owned(), decisions);
        }
    }

    Some(report)
}

fn latest_dreaming_receipt(
    learning_root: &Path,
    dreaming_dir: &crate::platform::Dir,
    id: &str,
    base: &Value,
) -> Option<(String, Value)> {
    let receipt_dir = open_sub_dir_nofollow(dreaming_dir, id).ok()?;
    let entries = fs::read_dir(learning_root.join("dreaming").join(id)).ok()?;

    let mut files: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| {
            name.len() == 13
                && name.ends_with(".json")
                && name[..8].bytes().all(|b| b.is_ascii_digit())
        })
        .collect();
    files.sort();

    let mut unreadable = 0usize;
    for name in files.iter().rev() {
        if let Ok(Some(bytes)) = read_bounded_in(&receipt_dir, name, DEFAULT_JSON_LIMIT) {
            if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                let status = val
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("proposed");
                let decisions = val
                    .get("decisions")
                    .cloned()
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                return Some((infer_receipt_status(status, unreadable), decisions));
            }
        }
        unreadable += 1;
    }

    if unreadable == 0 {
        return None;
    }

    let base_status = base
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("proposed");
    let base_decisions = base
        .get("decisions")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));

    Some((
        infer_receipt_status(base_status, unreadable),
        base_decisions,
    ))
}

fn infer_receipt_status(status: &str, unreadable: usize) -> String {
    if unreadable == 0 {
        return status.to_owned();
    }

    match status {
        "applied" => "undone".to_owned(),
        "proposed" => "dismissed".to_owned(),
        other => other.to_owned(),
    }
}

fn summarize_dreaming_report(mut report: Value) -> Value {
    if let Some(obj) = report.as_object_mut() {
        if let Some(changes) = obj.get("changes").and_then(Value::as_array) {
            let mapped: Vec<Value> = changes
                .iter()
                .map(|change| {
                    let after = change.get("after");
                    json!({
                        "id": after.and_then(|a| a.get("id")).cloned().unwrap_or(Value::Null),
                        "title": after.and_then(|a| a.get("title")).cloned().unwrap_or(Value::Null),
                        "status": after.and_then(|a| a.get("status")).cloned().unwrap_or(Value::Null),
                        "reason": change.get("reason").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect();
            obj.insert("changes".to_owned(), Value::Array(mapped));
        }
    }

    report
}

fn is_valid_dreaming_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("dream-") else {
        return false;
    };

    (1..=70).contains(&rest.len())
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
