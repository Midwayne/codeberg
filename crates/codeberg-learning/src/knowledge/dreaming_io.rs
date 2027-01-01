//! Immutable dreaming receipt I/O and receipt-chain lookup helpers.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::error::LearningError;
use crate::io::{read_json_optional, resolve_contained_path};
use crate::knowledge::dreaming_projection::{
    infer_receipt_status, DreamingReceipt, DreamingReport,
};
use crate::knowledge::redact::redact_error;

/// Atomically creates a new JSON file without overwriting existing immutable artifacts.
pub(crate) fn write_json_immutable<T: serde::Serialize>(
    root: &Path,
    rel: &Path,
    value: &T,
) -> Result<bool, LearningError> {
    let target = resolve_contained_path(root, rel)?;

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|err| LearningError::Storage(err.to_string()))?;
    }

    let bytes =
        serde_json::to_vec_pretty(value).map_err(|err| LearningError::Storage(err.to_string()))?;

    let mut file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
    {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(err) => return Err(LearningError::Storage(err.to_string())),
    };

    file.write_all(&bytes)
        .map_err(|err| LearningError::Storage(err.to_string()))?;
    file.write_all(b"\n")
        .map_err(|err| LearningError::Storage(err.to_string()))?;
    file.sync_all()
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    Ok(true)
}

/// Reads the latest readable numbered receipt under `dreaming/<id>/`, safely inferring unreadable ones.
pub(crate) fn read_latest_receipt(
    root: &Path,
    id: &str,
    base: &DreamingReport,
) -> Result<DreamingReceipt, LearningError> {
    let rel_dir = PathBuf::from("dreaming").join(id);
    let dir = resolve_contained_path(root, &rel_dir)?;

    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DreamingReceipt {
                status: base.status,
                decisions: base.decisions.clone(),
            });
        }
        Err(err) => return Err(LearningError::Storage(err.to_string())),
    };

    let mut files: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            name.len() == 13
                && name.ends_with(".json")
                && name[..8].bytes().all(|b| b.is_ascii_digit())
        })
        .collect();
    files.sort();

    let mut unreadable = 0usize;

    for name in files.iter().rev() {
        if let Ok(Some(receipt)) = read_json_optional::<DreamingReceipt>(root, &rel_dir.join(name))
        {
            return Ok(DreamingReceipt {
                status: infer_receipt_status(receipt.status, unreadable),
                decisions: receipt.decisions,
            });
        }

        unreadable += 1;
    }

    Ok(DreamingReceipt {
        status: infer_receipt_status(base.status, unreadable),
        decisions: base.decisions.clone(),
    })
}

/// Lists active and newer failed `consolidate_knowledge` jobs matching `local_views`.
pub(crate) fn list_dreaming_jobs(root: &Path, latest_report_ts: &str) -> Vec<Value> {
    let mut jobs = Vec::new();

    for status in ["pending", "processing", "failed"] {
        let rel = PathBuf::from("jobs").join(status);
        let Ok(dir) = resolve_contained_path(root, &rel) else {
            continue;
        };

        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };

            if !name.ends_with(".json") {
                continue;
            }

            let Ok(Some(job)) = read_json_optional::<Value>(root, &rel.join(name)) else {
                continue;
            };

            if job.get("type").and_then(Value::as_str) != Some("consolidate_knowledge") {
                continue;
            }

            if status == "failed" {
                let updated = job.get("updated_at").and_then(Value::as_str).unwrap_or("");

                if updated <= latest_report_ts {
                    continue;
                }
            }

            jobs.push(job);
        }
    }

    jobs.sort_by(|left, right| {
        let a = left.get("created_at").and_then(Value::as_str).unwrap_or("");
        let b = right
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or("");
        b.cmp(a)
    });

    jobs.into_iter()
        .take(5)
        .map(|job| {
            let last_error = job
                .get("last_error")
                .and_then(Value::as_str)
                .map(redact_error);

            json!({
                "job_id": job.get("job_id").cloned().unwrap_or(Value::Null),
                "interaction_id": job.get("interaction_id").cloned().unwrap_or(Value::Null),
                "status": job.get("status").cloned().unwrap_or(Value::Null),
                "last_error": last_error,
                "next_attempt_at": job.get("next_attempt_at").cloned().unwrap_or(Value::Null),
            })
        })
        .collect()
}
