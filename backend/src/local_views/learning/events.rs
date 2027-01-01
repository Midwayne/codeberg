use super::super::io::{open_dir_nofollow, read_bounded_in, DEFAULT_JSON_LIMIT};
use super::super::LocalViewResult;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub(super) const EXTRACTION_VERSION: u64 = 2;

const MAX_EVENT_LOG_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn list_dataset_bucket(
    learning_root: &Path,
    bucket: &str,
) -> LocalViewResult<Vec<Value>> {
    let dir_path = learning_root.join("datasets").join(bucket);
    let Ok(dir) = open_dir_nofollow(&dir_path) else {
        return Ok(Vec::new());
    };

    let Ok(entries) = fs::read_dir(&dir_path) else {
        return Ok(Vec::new());
    };

    let mut rows = Vec::new();
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !name.ends_with(".json") {
            continue;
        }
        let Ok(Some(bytes)) = read_bounded_in(&dir, &name, DEFAULT_JSON_LIMIT) else {
            continue;
        };
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            rows.push(value);
        }
    }

    Ok(rows)
}

pub(super) fn read_events(learning_root: &Path) -> LocalViewResult<Vec<Value>> {
    let dir_path = learning_root.join("events");
    let Ok(dir) = open_dir_nofollow(&dir_path) else {
        return Ok(Vec::new());
    };

    let Ok(entries) = fs::read_dir(&dir_path) else {
        return Ok(Vec::new());
    };

    let mut files: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".jsonl"))
        .collect();
    files.sort();

    let mut events = Vec::new();
    for file in files {
        let Ok(Some(bytes)) = read_bounded_in(&dir, &file, MAX_EVENT_LOG_BYTES) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Ok(value) = serde_json::from_str::<Value>(line) {
                events.push(value);
            }
        }
    }

    Ok(events)
}

/// Compute per-interaction source revision hashes matching `agent/src/core/learning/revision.ts`.
pub(super) fn interaction_revisions(events: &[Value]) -> HashMap<String, String> {
    let mut attempts: HashMap<String, Vec<String>> = HashMap::new();
    let mut interaction_for_attempt: HashMap<String, String> = HashMap::new();
    let mut feedback: HashMap<String, Vec<String>> = HashMap::new();

    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("attempt_recorded") {
            continue;
        }
        let Some(att) = event.get("attempt") else {
            continue;
        };
        let (Some(att_id), Some(int_id)) = (
            att.get("attempt_id").and_then(Value::as_str),
            att.get("interaction_id").and_then(Value::as_str),
        ) else {
            continue;
        };

        attempts
            .entry(int_id.to_owned())
            .or_default()
            .push(att_id.to_owned());
        interaction_for_attempt.insert(att_id.to_owned(), int_id.to_owned());
    }

    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("feedback_recorded") {
            continue;
        }
        let Some(fb) = event.get("feedback") else {
            continue;
        };
        let (Some(att_id), Some(fb_id)) = (
            fb.get("attempt_id").and_then(Value::as_str),
            fb.get("feedback_id").and_then(Value::as_str),
        ) else {
            continue;
        };

        if let Some(int_id) = interaction_for_attempt.get(att_id) {
            feedback
                .entry(int_id.clone())
                .or_default()
                .push(fb_id.to_owned());
        }
    }

    attempts
        .into_iter()
        .map(|(int_id, att_ids)| {
            let fb_ids = feedback.remove(&int_id).unwrap_or_default();
            let payload = json!({ "attempts": att_ids, "feedback": fb_ids }).to_string();
            let digest = format!("{:x}", Sha256::digest(payload.as_bytes()));
            (int_id, digest)
        })
        .collect()
}

pub(super) fn effective_feedback(events: &[Value]) -> HashMap<String, &Value> {
    let mut current: HashMap<String, &Value> = HashMap::new();

    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("feedback_recorded") {
            continue;
        }
        let Some(fb) = event.get("feedback") else {
            continue;
        };
        let Some(att_id) = fb.get("attempt_id").and_then(Value::as_str) else {
            continue;
        };

        let ts = fb.get("timestamp").and_then(Value::as_str).unwrap_or("");
        let replace = current
            .get(att_id)
            .is_none_or(|prev| ts >= prev.get("timestamp").and_then(Value::as_str).unwrap_or(""));

        if replace {
            current.insert(att_id.to_owned(), fb);
        }
    }

    current
}

pub(super) fn is_valid_hex_id(id: &str, prefix: &str) -> bool {
    let Some(hex) = id.strip_prefix(prefix) else {
        return false;
    };

    hex.len() == 24
        && hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}
