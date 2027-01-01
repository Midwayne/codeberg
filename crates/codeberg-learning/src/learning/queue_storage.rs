//! Filesystem storage helpers for durable learning jobs.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::LearningError;
use crate::io::{read_json_optional, resolve_contained_path, write_json_atomic};

use super::queue_types::{JobStatus, LearningJob};

pub(super) fn rel_path(status: JobStatus, job_id: &str) -> PathBuf {
    Path::new("jobs")
        .join(status.as_str())
        .join(format!("{job_id}.json"))
}

pub(super) fn write_job(
    root: &Path,
    status: JobStatus,
    job: &LearningJob,
) -> Result<(), LearningError> {
    write_json_atomic(root, &rel_path(status, &job.job_id), job)
}

pub(super) fn transition(
    root: &Path,
    from: JobStatus,
    to: JobStatus,
    job: &LearningJob,
) -> Result<(), LearningError> {
    write_job(root, to, job)?;

    if from != to {
        remove_if_exists(root, from, &job.job_id);
    }

    Ok(())
}

pub(super) fn remove_if_exists(root: &Path, status: JobStatus, job_id: &str) {
    if let Ok(path) = resolve_contained_path(root, &rel_path(status, job_id)) {
        let _ = fs::remove_file(path);
    }
}

pub(super) fn find_job(root: &Path, job_id: &str) -> Result<Option<LearningJob>, LearningError> {
    for status in JobStatus::ALL {
        let rel = rel_path(status, job_id);

        if let Ok(Some(job)) = read_json_optional::<LearningJob>(root, &rel) {
            return Ok(Some(job));
        }
    }

    Ok(None)
}

pub(super) fn list_jobs(root: &Path, status: JobStatus) -> Result<Vec<LearningJob>, LearningError> {
    let dir = resolve_contained_path(root, &Path::new("jobs").join(status.as_str()))?;

    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(LearningError::Storage(err.to_string())),
    };

    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json"))
        .collect();

    names.sort();

    let mut jobs = Vec::new();

    for name in names {
        let rel = Path::new("jobs").join(status.as_str()).join(&name);

        if let Ok(Some(job)) = read_json_optional::<LearningJob>(root, &rel) {
            jobs.push(job);
        }
    }

    Ok(jobs)
}
