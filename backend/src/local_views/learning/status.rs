use super::super::io::{
    open_dir_nofollow, open_sub_dir_nofollow, read_bounded_in, validate_safe_segment,
    DEFAULT_JSON_LIMIT,
};
use super::super::redact::redact_str;
use super::super::{LocalViewError, LocalViewResult};
use super::{read_learning_settings, LearningSettings};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

const JOB_STATUSES: [&str; 4] = ["pending", "processing", "completed", "failed"];

/// Read queue counts and active job count (`GET /api/learning/status`), or one job by `job_id`.
pub fn read_learning_status(learning_root: &Path, job_id: Option<&str>) -> LocalViewResult<Value> {
    read_learning_status_with_worker(learning_root, job_id, false)
}

/// Read queue counts with live worker processing state, or one redacted job by `job_id`.
pub fn read_learning_status_with_worker(
    learning_root: &Path,
    job_id: Option<&str>,
    worker_processing: bool,
) -> LocalViewResult<Value> {
    if let Some(id) = job_id {
        if !validate_safe_segment(id) {
            return Err(LocalViewError::bad_request("invalid job_id"));
        }

        for status in JOB_STATUSES {
            if let Some(job) = read_job_file(learning_root, status, id)? {
                return Ok(job);
            }
        }

        return Ok(Value::Null);
    }

    let settings = read_learning_settings(learning_root)?.settings;
    let now = OffsetDateTime::now_utc();
    let pending = list_jobs(learning_root, "pending")?;
    let processing = list_jobs(learning_root, "processing")?;
    let completed = list_jobs(learning_root, "completed")?;
    let failed = list_jobs(learning_root, "failed")?;

    let active_pending = pending
        .iter()
        .filter(|job| is_job_due(job, now) && is_job_enabled(job, &settings))
        .count();
    let active_processing = processing
        .iter()
        .filter(|job| is_job_enabled(job, &settings))
        .count();
    let active = active_pending + active_processing;
    let working = worker_processing || !processing.is_empty();

    Ok(json!({
        "pending": pending.len(),
        "processing": processing.len(),
        "completed": completed.len(),
        "failed": failed.len(),
        "active": active,
        "working": working,
    }))
}

pub(super) fn list_jobs(learning_root: &Path, status: &str) -> LocalViewResult<Vec<Value>> {
    let dir_path = learning_root.join("jobs").join(status);
    let Ok(dir) = open_dir_nofollow(&dir_path) else {
        return Ok(Vec::new());
    };

    let Ok(entries) = fs::read_dir(&dir_path) else {
        return Ok(Vec::new());
    };

    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();

    let mut jobs = Vec::new();
    for name in names {
        let Ok(Some(bytes)) = read_bounded_in(&dir, &name, DEFAULT_JSON_LIMIT) else {
            continue;
        };
        if let Ok(job) = serde_json::from_slice::<Value>(&bytes) {
            jobs.push(job);
        }
    }

    Ok(jobs)
}

fn read_job_file(
    learning_root: &Path,
    status: &str,
    job_id: &str,
) -> LocalViewResult<Option<Value>> {
    let Ok(jobs_dir) = open_dir_nofollow(&learning_root.join("jobs")) else {
        return Ok(None);
    };
    let Ok(status_dir) = open_sub_dir_nofollow(&jobs_dir, status) else {
        return Ok(None);
    };

    let Ok(Some(bytes)) =
        read_bounded_in(&status_dir, &format!("{job_id}.json"), DEFAULT_JSON_LIMIT)
    else {
        return Ok(None);
    };

    let Some(mut job) = serde_json::from_slice::<Value>(&bytes).ok() else {
        return Ok(None);
    };

    if let Some(obj) = job.as_object_mut() {
        if let Some(err) = obj.get("last_error").and_then(Value::as_str) {
            obj.insert("last_error".to_owned(), Value::String(redact_str(err)));
        }
    }

    Ok(Some(job))
}

fn is_job_due(job: &Value, now: OffsetDateTime) -> bool {
    let Some(due) = job.get("next_attempt_at").and_then(Value::as_str) else {
        return true;
    };

    OffsetDateTime::parse(due, &Rfc3339).map_or(true, |parsed| parsed <= now)
}

fn is_job_enabled(job: &Value, settings: &LearningSettings) -> bool {
    if !settings.enabled {
        return false;
    }

    let kind = job.get("type").and_then(Value::as_str).unwrap_or("");
    let interaction_id = job
        .get("interaction_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let source_refresh = job
        .get("source_refresh")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    match kind {
        "evaluate_output" => settings.datasets && settings.evals,
        "extract_profile" => settings.profile,
        "sync_portable" => settings.portable,
        "rewrite_portable" => settings.portable && settings.knowledge,
        "extract_dataset" => {
            settings.datasets
                && (settings.kinds.retrieval
                    || settings.kinds.sft
                    || settings.kinds.preferences
                    || settings.kinds.rlvr
                    || settings.kinds.hard_negatives
                    || settings.kinds.hard_negative_candidates)
        }
        "consolidate_knowledge" => {
            let daily = interaction_id.starts_with("dream-daily-");
            settings.knowledge && any_category_enabled(settings) && (!daily || settings.dreaming)
        }
        "extract_knowledge" => {
            let capture_ok = if source_refresh {
                settings.knowledge_refresh
            } else {
                settings.knowledge_capture
            };
            settings.knowledge && any_category_enabled(settings) && capture_ok
        }
        _ => false,
    }
}

fn any_category_enabled(settings: &LearningSettings) -> bool {
    let cats = &settings.categories;
    cats.services || cats.flows || cats.concepts || cats.debugging || cats.procedures
}
