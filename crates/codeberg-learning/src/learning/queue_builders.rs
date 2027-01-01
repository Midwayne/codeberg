//! Job construction, dedup retention, and rerun transition helpers for `DurableJobQueue`.

use std::path::Path;

use chrono::{DateTime, Duration, Utc};

use crate::error::LearningError;

use super::queue::EnqueueOptions;
use super::queue_recovery::fmt_time;
use super::queue_storage::{find_job, transition, write_job};
use super::queue_types::{FailureCategory, JobKind, JobStatus, LearningJob, BACKOFF_MS};
use super::redact::redact_str;
use super::types::now_rfc3339;

pub(super) fn is_due(job: &LearningJob, now: DateTime<Utc>) -> bool {
    let Some(ref due) = job.next_attempt_at else {
        return true;
    };

    DateTime::parse_from_rfc3339(due).map_or(true, |parsed| parsed.with_timezone(&Utc) <= now)
}

pub(super) fn retain_existing(
    root: &Path,
    existing: &LearningJob,
    options: EnqueueOptions,
) -> Result<bool, LearningError> {
    if existing.status == JobStatus::Processing && options.requeue_completed {
        let mut updated = existing.clone();
        updated.rerun_requested = Some(true);
        updated.source_refresh = existing.source_refresh && options.source_refresh;
        write_job(root, JobStatus::Processing, &updated)?;
        return Ok(true);
    }

    let requeueable = matches!(existing.status, JobStatus::Completed | JobStatus::Failed);

    if !(options.requeue_completed && requeueable) {
        if existing.source_refresh && options.requeue_completed && !options.source_refresh {
            let mut updated = existing.clone();
            updated.source_refresh = false;
            write_job(root, existing.status, &updated)?;
        }
        return Ok(true);
    }

    Ok(false)
}

pub(super) fn requeue_if_rerun(
    root: &Path,
    job_id: &str,
    now: DateTime<Utc>,
) -> Result<bool, LearningError> {
    let Some(current) = find_job(root, job_id)? else {
        return Ok(false);
    };

    if current.status != JobStatus::Processing || !current.rerun_requested.unwrap_or(false) {
        return Ok(false);
    }

    let mut next = current;
    next.status = JobStatus::Pending;
    next.updated_at = fmt_time(now);
    next.attempt_count = 0;
    next.retry_cycles = None;
    next.last_error = None;
    next.last_error_category = None;
    next.next_attempt_at = None;
    next.lease_expires_at = None;
    next.rerun_requested = None;

    transition(root, JobStatus::Processing, JobStatus::Pending, &next)?;
    Ok(true)
}

pub(super) fn build_pending_job(
    job_id: String,
    kind: JobKind,
    interaction_id: &str,
    existing: Option<&LearningJob>,
    options: EnqueueOptions,
) -> LearningJob {
    let timestamp = now_rfc3339();
    let keep_history = !options.requeue_completed;

    LearningJob {
        job_id,
        kind,
        interaction_id: interaction_id.to_owned(),
        source_revision: existing.and_then(|j| j.source_revision.clone()),
        extraction_version: existing.and_then(|j| j.extraction_version),
        source_code_revision: existing.and_then(|j| j.source_code_revision.clone()),
        source_refresh: options.source_refresh,
        created_at: existing.map_or_else(|| timestamp.clone(), |j| j.created_at.clone()),
        updated_at: timestamp,
        attempt_count: if keep_history {
            existing.map_or(0, |j| j.attempt_count)
        } else {
            0
        },
        status: JobStatus::Pending,
        last_error: keep_history
            .then(|| existing.and_then(|j| j.last_error.clone()))
            .flatten(),
        last_error_category: keep_history
            .then(|| existing.and_then(|j| j.last_error_category))
            .flatten(),
        last_attempt_at: existing.and_then(|j| j.last_attempt_at.clone()),
        next_attempt_at: None,
        lease_expires_at: None,
        rerun_requested: None,
        retry_cycles: keep_history
            .then(|| existing.and_then(|j| j.retry_cycles))
            .flatten(),
    }
}

pub(super) fn build_failed_job(
    job: &LearningJob,
    current: Option<&LearningJob>,
    category: FailureCategory,
    error: &str,
    permanent: bool,
    now: DateTime<Utc>,
) -> LearningJob {
    let rerun = current.and_then(|j| j.rerun_requested).unwrap_or(false);
    let idx = job
        .attempt_count
        .saturating_sub(1)
        .min((BACKOFF_MS.len() - 1) as u32) as usize;
    let delay_ms = if rerun { 0 } else { BACKOFF_MS[idx] };

    let mut next = job.clone();
    next.source_refresh = current.map_or(job.source_refresh, |j| j.source_refresh);
    next.status = if permanent {
        JobStatus::Failed
    } else {
        JobStatus::Pending
    };
    next.updated_at = fmt_time(now);
    next.last_error = Some(redact_str(error));
    next.last_error_category = Some(category);
    next.lease_expires_at = None;
    next.next_attempt_at =
        (!permanent).then(|| fmt_time(now + Duration::milliseconds(delay_ms as i64)));
    next
}
