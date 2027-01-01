//! Durable filesystem job queue matching `local_views::learning::status` and `queue/*.ts`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

use crate::error::LearningError;

use super::queue_builders::{
    build_failed_job, build_pending_job, is_due, requeue_if_rerun, retain_existing,
};
use super::queue_recovery::{fmt_time, recover_after_outage, recover_expired};
use super::queue_storage::{find_job, list_jobs, remove_if_exists, transition, write_job};
use super::queue_types::{
    is_transient_failure, FailureCategory, JobKind, JobStatus, LearningJob, QueueCounts,
    DEFAULT_LEASE_MS, MAX_ATTEMPTS,
};
use super::types::stable_id;

/// Options controlling idempotent enqueue and rerun semantics.
#[derive(Debug, Clone, Copy, Default)]
pub struct EnqueueOptions {
    pub requeue_completed: bool,
    pub source_refresh: bool,
}

/// Thread-safe durable queue storing JSON files under `<learning_root>/jobs/<status>/`.
#[derive(Clone)]
pub struct DurableJobQueue {
    root: PathBuf,
    lease_ms: u64,
    lock: Arc<Mutex<()>>,
}

impl DurableJobQueue {
    /// Creates a durable queue rooted at `learning_root` with the default 10-minute lease.
    pub fn new(root: PathBuf) -> Self {
        Self::with_lease_ms(root, DEFAULT_LEASE_MS)
    }

    /// Creates a durable queue with a custom lease duration in milliseconds.
    pub fn with_lease_ms(root: PathBuf, lease_ms: u64) -> Self {
        Self {
            root,
            lease_ms,
            lock: Arc::new(Mutex::new(())),
        }
    }

    /// Returns the learning root directory path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Enqueues a job idempotently using `stable_id("job", &[kind, interaction_id])`.
    pub fn enqueue(
        &self,
        kind: JobKind,
        interaction_id: &str,
        options: EnqueueOptions,
    ) -> Result<LearningJob, LearningError> {
        let _guard = self.lock_queue()?;
        let job_id = stable_id("job", &[kind.as_str(), interaction_id]);
        let existing = find_job(&self.root, &job_id)?;

        if let Some(ref prev) = existing {
            if retain_existing(&self.root, prev, options)? {
                return Ok(prev.clone());
            }
        }

        let job = build_pending_job(
            job_id.clone(),
            kind,
            interaction_id,
            existing.as_ref(),
            options,
        );
        write_job(&self.root, JobStatus::Pending, &job)?;

        if let Some(prev) = existing.filter(|p| p.status != JobStatus::Pending) {
            remove_if_exists(&self.root, prev.status, &job_id);
        }

        Ok(job)
    }

    /// Claims the next eligible pending job at `now`, returning `None` when paused.
    pub fn claim(
        &self,
        kind_filter: Option<JobKind>,
        paused: bool,
        now: DateTime<Utc>,
    ) -> Result<Option<LearningJob>, LearningError> {
        if paused {
            return Ok(None);
        }

        let _guard = self.lock_queue()?;

        for job in list_jobs(&self.root, JobStatus::Pending)? {
            if kind_filter.is_some_and(|k| job.kind != k) || !is_due(&job, now) {
                continue;
            }

            let mut claimed = job;
            claimed.status = JobStatus::Processing;
            claimed.updated_at = fmt_time(now);
            claimed.attempt_count += 1;
            claimed.last_attempt_at = Some(fmt_time(now));
            claimed.lease_expires_at =
                Some(fmt_time(now + Duration::milliseconds(self.lease_ms as i64)));

            transition(
                &self.root,
                JobStatus::Pending,
                JobStatus::Processing,
                &claimed,
            )?;
            return Ok(Some(claimed));
        }

        Ok(None)
    }

    /// Releases a claimed job back to `pending` without penalizing attempt count.
    pub fn release(&self, job: &LearningJob, now: DateTime<Utc>) -> Result<(), LearningError> {
        let _guard = self.lock_queue()?;
        let mut next = find_job(&self.root, &job.job_id)?.unwrap_or_else(|| job.clone());

        next.status = JobStatus::Pending;
        next.updated_at = fmt_time(now);
        next.attempt_count = job.attempt_count.saturating_sub(1);
        next.lease_expires_at = None;
        next.next_attempt_at = None;
        next.rerun_requested = None;

        transition(&self.root, JobStatus::Processing, JobStatus::Pending, &next)
    }

    /// Marks a claimed job completed, or immediately requeues it when `rerun_requested` is set.
    pub fn complete(&self, job: &LearningJob, now: DateTime<Utc>) -> Result<(), LearningError> {
        let _guard = self.lock_queue()?;

        if requeue_if_rerun(&self.root, &job.job_id, now)? {
            return Ok(());
        }

        let mut completed = job.clone();
        completed.status = JobStatus::Completed;
        completed.updated_at = fmt_time(now);
        completed.lease_expires_at = None;
        completed.next_attempt_at = None;
        completed.last_error = None;
        completed.last_error_category = None;
        completed.retry_cycles = None;

        transition(
            &self.root,
            JobStatus::Processing,
            JobStatus::Completed,
            &completed,
        )
    }

    /// Fails a claimed job with exponential backoff, or moves it to `failed` once exhausted.
    pub fn fail(
        &self,
        job: &LearningJob,
        category: FailureCategory,
        error: &str,
        transient_override: Option<bool>,
        now: DateTime<Utc>,
    ) -> Result<LearningJob, LearningError> {
        let _guard = self.lock_queue()?;
        let transient = transient_override.unwrap_or_else(|| is_transient_failure(category));
        let permanent = !transient || job.attempt_count >= MAX_ATTEMPTS;

        if permanent && requeue_if_rerun(&self.root, &job.job_id, now)? {
            return find_job(&self.root, &job.job_id)?
                .ok_or_else(|| LearningError::Storage("requeued job disappeared".into()));
        }

        let current = find_job(&self.root, &job.job_id)?;
        let next = build_failed_job(job, current.as_ref(), category, error, permanent, now);
        transition(&self.root, JobStatus::Processing, next.status, &next)?;
        Ok(next)
    }

    /// Requeues failed outage jobs after their exponential cool-down elapses.
    pub fn recover_after_outage(&self, now: DateTime<Utc>) -> Result<usize, LearningError> {
        let _guard = self.lock_queue()?;
        recover_after_outage(&self.root, now)
    }

    /// Recovers processing jobs whose leases have expired.
    pub fn recover_expired(&self, now: DateTime<Utc>) -> Result<usize, LearningError> {
        let _guard = self.lock_queue()?;
        recover_expired(&self.root, now)
    }

    /// Returns one job by ID across all status buckets.
    pub fn get(&self, job_id: &str) -> Result<Option<LearningJob>, LearningError> {
        let _guard = self.lock_queue()?;
        find_job(&self.root, job_id)
    }

    /// Lists all valid jobs in a single status bucket sorted by filename.
    pub fn list(&self, status: JobStatus) -> Result<Vec<LearningJob>, LearningError> {
        let _guard = self.lock_queue()?;
        list_jobs(&self.root, status)
    }

    /// Returns counts for every queue bucket.
    pub fn counts(&self) -> Result<QueueCounts, LearningError> {
        let _guard = self.lock_queue()?;

        Ok(QueueCounts {
            pending: list_jobs(&self.root, JobStatus::Pending)?.len(),
            processing: list_jobs(&self.root, JobStatus::Processing)?.len(),
            completed: list_jobs(&self.root, JobStatus::Completed)?.len(),
            failed: list_jobs(&self.root, JobStatus::Failed)?.len(),
        })
    }

    /// Returns the `GET /api/learning/status` payload matching `local_views::learning::status`.
    pub fn status_snapshot(&self, job_id: Option<&str>) -> Result<Value, LearningError> {
        if let Some(id) = job_id {
            let Some(job) = self.get(id)? else {
                return Ok(Value::Null);
            };
            return serde_json::to_value(job)
                .map_err(|err| LearningError::Storage(err.to_string()));
        }

        let pending = self.list(JobStatus::Pending)?;
        let processing = self.list(JobStatus::Processing)?;
        let completed = self.list(JobStatus::Completed)?;
        let failed = self.list(JobStatus::Failed)?;
        let mut active = Vec::with_capacity(pending.len() + processing.len());
        active.extend(pending.iter().cloned());
        active.extend(processing.iter().cloned());

        Ok(json!({
            "pending": pending.len(),
            "processing": processing.len(),
            "completed": completed.len(),
            "failed": failed.len(),
            "active": active,
            "working": !active.is_empty(),
        }))
    }

    fn lock_queue(&self) -> Result<std::sync::MutexGuard<'_, ()>, LearningError> {
        self.lock
            .lock()
            .map_err(|_| LearningError::Storage("job queue lock poisoned".into()))
    }
}
