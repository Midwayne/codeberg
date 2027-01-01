//! Outage cool-down and expired-lease recovery for durable learning jobs.

use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};

use crate::error::LearningError;

use super::queue_storage::{list_jobs, transition};
use super::queue_types::{
    is_outage, FailureCategory, JobStatus, MAX_ATTEMPTS, MAX_RETRY_CYCLES, OUTAGE_COOLDOWN_MS,
};

pub(super) fn recover_after_outage(
    root: &Path,
    now: DateTime<Utc>,
) -> Result<usize, LearningError> {
    let mut recovered = 0usize;

    for job in list_jobs(root, JobStatus::Failed)? {
        let cycles = job.retry_cycles.unwrap_or(0);

        if job.attempt_count < MAX_ATTEMPTS
            || !is_outage(job.last_error_category)
            || cycles >= MAX_RETRY_CYCLES
        {
            continue;
        }

        let cooldown_ms = OUTAGE_COOLDOWN_MS * (1u64 << cycles);
        let Ok(updated) = DateTime::parse_from_rfc3339(&job.updated_at) else {
            continue;
        };

        let elapsed = now
            .signed_duration_since(updated.with_timezone(&Utc))
            .num_milliseconds();

        if elapsed < cooldown_ms as i64 {
            continue;
        }

        let mut next = job;
        next.status = JobStatus::Pending;
        next.updated_at = fmt_time(now);
        next.attempt_count = 0;
        next.retry_cycles = Some(cycles + 1);
        next.next_attempt_at = Some(fmt_time(now));
        next.lease_expires_at = None;

        transition(root, JobStatus::Failed, JobStatus::Pending, &next)?;
        recovered += 1;
    }

    Ok(recovered)
}

pub(super) fn recover_expired(root: &Path, now: DateTime<Utc>) -> Result<usize, LearningError> {
    let mut recovered = 0usize;

    for job in list_jobs(root, JobStatus::Processing)? {
        if let Some(ref lease) = job.lease_expires_at {
            if let Ok(parsed) = DateTime::parse_from_rfc3339(lease) {
                if parsed.with_timezone(&Utc) > now {
                    continue;
                }
            }
        }

        let rerun = job.rerun_requested.unwrap_or(false);
        let status = if job.attempt_count >= MAX_ATTEMPTS && !rerun {
            JobStatus::Failed
        } else {
            JobStatus::Pending
        };

        let mut next = job;
        next.status = status;
        next.updated_at = fmt_time(now);
        next.last_error = Some("worker lease expired".into());
        next.last_error_category =
            if status == JobStatus::Pending && is_outage(next.last_error_category) {
                next.last_error_category
            } else {
                Some(FailureCategory::ProcessCrash)
            };

        if rerun {
            next.attempt_count = 0;
            next.rerun_requested = None;
        }

        next.next_attempt_at = (status == JobStatus::Pending).then(|| fmt_time(now));
        next.lease_expires_at = None;

        transition(root, JobStatus::Processing, status, &next)?;
        recovered += 1;
    }

    Ok(recovered)
}

pub(super) fn fmt_time(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Millis, true)
}
