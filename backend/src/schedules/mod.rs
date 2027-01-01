//! Durable per-project schedules and background job queue ownership (R3-2).
//!
//! Matches Node's on-disk JSON schema under `<sessions_dir>/.schedules/queue.json`
//! and `<sessions_dir>/.jobs/<chat_id>/<job_id>.json` so Rust can own scheduling
//! and background recovery independently of open browser tabs.

mod background;
mod background_io;
mod cadence;
mod dispatch;
mod error;
mod fs_ops;
mod runner;
mod store;
mod tick;
mod types;
mod validation;

use std::future::Future;
use std::pin::Pin;

pub use background::{
    background_job_id, background_public_status, BackgroundStore, BACKGROUND_INTERRUPTED_ERROR,
    JOBS_DIR,
};
pub use cadence::{next_due_at, now_unix_ms, reserve_schedule, MAX_CHAT_SCHEDULES};
pub use error::ScheduleError;
pub use runner::ProjectScheduler;
#[cfg(unix)]
pub use store::discover_pending_queues;
pub use store::{project_sessions_dir, ScheduleStore, QUEUE_FILE, SCHEDULES_DIR};
pub use types::{
    scheduled_follow_up_message, scheduled_selection, AdmitOutcome, BackgroundJob,
    BackgroundJobStatus, BackgroundJobSummary, DispatchRequest, RunOutcomeStatus, RunSnapshot,
    ScheduleInput, ScheduleOwner, ScheduleStatus, ScheduledRun, ToolOutcome,
};
pub use validation::{
    is_valid_background_job_id, is_valid_id, new_schedule, occurrence_request_id,
    MAX_BACKGROUND_JOB_IDS, MAX_DATE_MS, MAX_PROMPT_UTF16_LEN, MAX_TOOL_CALL_ID_UTF16_LEN,
    MIN_REPEAT_SECONDS,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Dependency-inverted bridge between the durable scheduler and the active run manager.
pub trait ScheduleDispatcher: Send + Sync {
    fn initialize(&self) -> BoxFuture<'_, Result<(), ScheduleError>> {
        Box::pin(async { Ok(()) })
    }

    fn find_request<'a>(
        &'a self,
        chat_id: &'a str,
        request_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RunSnapshot>, ScheduleError>>;

    fn find_run<'a>(
        &'a self,
        chat_id: &'a str,
        run_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<RunSnapshot>, ScheduleError>>;

    fn admit<'a>(
        &'a self,
        request: DispatchRequest,
    ) -> BoxFuture<'a, Result<AdmitOutcome, ScheduleError>>;

    fn abort_request<'a>(
        &'a self,
        _chat_id: &'a str,
        _request_id: &'a str,
    ) -> BoxFuture<'a, Result<bool, ScheduleError>> {
        Box::pin(async { Ok(false) })
    }
}
