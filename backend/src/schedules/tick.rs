//! Tick reconciliation, occurrence reservation, and crash-safe admission loop.

use super::dispatch::{admit_scheduled, is_due, ready_prompt, settle_schedule};
use super::{
    now_unix_ms, occurrence_request_id, ProjectScheduler, ScheduleError, ScheduleStatus,
    ScheduledRun,
};
use std::sync::atomic::{AtomicBool, Ordering};

impl ProjectScheduler {
    pub async fn tick_now(&self) -> Result<(), ScheduleError> {
        self.tick(now_unix_ms()).await
    }

    /// Runs one reconciliation and dispatch pass, coalescing concurrent tick callers.
    pub async fn tick(&self, now_ms: i64) -> Result<(), ScheduleError> {
        if self.is_closed() {
            return Ok(());
        }

        if self
            .tick_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            let _wait = self.tick_lock.lock().await;
            return Ok(());
        }

        let _tick_guard = TickGuard(&self.tick_in_flight);
        let _lock = self.tick_lock.lock().await;

        self.process(now_ms).await
    }

    async fn process(&self, now_ms: i64) -> Result<(), ScheduleError> {
        self.dispatcher.initialize().await?;
        self.background.initialize(now_ms).await?;

        self.store
            .serial(async move {
                if self.is_closed() || !(self.can_dispatch)() {
                    return Ok(());
                }

                let mut jobs = self.store.read()?;

                for idx in 0..jobs.len() {
                    if self.is_closed() || !(self.can_dispatch)() {
                        break;
                    }

                    if !jobs[idx].status.is_active() {
                        continue;
                    }

                    if jobs[idx].status == ScheduleStatus::Scheduled
                        && !is_due(&self.background, &jobs[idx], now_ms, &self.unreadable).await
                    {
                        continue;
                    }

                    let mut last_persisted = serde_json::to_vec(&jobs[idx])?;

                    if let Err(err) = self
                        .advance(&mut jobs, idx, now_ms, &mut last_persisted)
                        .await
                    {
                        jobs[idx].status = ScheduleStatus::Failed;
                        jobs[idx].error = Some(err.to_string());
                    }

                    let after = serde_json::to_vec(&jobs[idx])?;
                    if after != last_persisted {
                        self.store.write(&jobs)?;
                    }
                }

                Ok(())
            })
            .await
    }

    async fn advance(
        &self,
        jobs: &mut [ScheduledRun],
        idx: usize,
        now_ms: i64,
        last_persisted: &mut Vec<u8>,
    ) -> Result<(), ScheduleError> {
        let chat_id = jobs[idx].chat_id.clone();
        let req_id = occurrence_request_id(&jobs[idx]);

        if let Some(existing) = self.dispatcher.find_request(&chat_id, &req_id).await? {
            if existing.is_settled() {
                settle_schedule(&mut jobs[idx], &existing, now_ms)?;
            }

            return Ok(());
        }

        if let Some(active) = self.dispatcher.find_run(&chat_id, None).await? {
            if !active.is_settled() {
                return Ok(());
            }
        }

        let prompt = ready_prompt(
            self.dispatcher.as_ref(),
            &self.background,
            &jobs[idx],
            now_ms,
            &self.unreadable,
        )
        .await?;

        let Some(prompt) = prompt else {
            return Ok(());
        };

        if self.is_closed() || !(self.can_dispatch)() {
            return Ok(());
        }

        // Reserve before admission. Restart reconciles the stable request ID first.
        jobs[idx].status = ScheduleStatus::Running;
        self.store.write(jobs)?;
        *last_persisted = serde_json::to_vec(&jobs[idx])?;

        if self.is_closed() || !(self.can_dispatch)() {
            return Ok(());
        }

        admit_scheduled(self.dispatcher.as_ref(), &mut jobs[idx], prompt).await
    }
}

struct TickGuard<'a>(&'a AtomicBool);

impl Drop for TickGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
