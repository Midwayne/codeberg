//! Active run manager and live stream owner for a single project's sessions directory.
mod abort;
pub mod admission;
mod consume;
mod content;
mod entry;
pub mod executor;
mod handle;
pub mod journal;
mod journal_io;
mod lifecycle;
mod payloads;
mod queue;
mod recovery_scan;
mod salvage;
pub mod stopping;
mod stream;
mod terminal;
mod types;

pub use abort::{AbortController, AbortReason, AbortSignal};
pub use admission::{request_fingerprint, run_id, AdmissionState};
pub use executor::{
    ExecutionEvent, ExecutionRequest, ExecutionStream, RunExecutor, RunHandle, RunStream,
};
pub use journal::{RunJournalWriter, StoredJournal, MAX_JOURNAL_BYTES};
pub use payloads::PAYLOAD_OFFLOAD_THRESHOLD;
pub use stopping::RunStops;
pub use terminal::{closing_chunks, INTERRUPTED_CALL_REASON};
pub use types::{
    BoxFuture, JournalEntry, MessageRefs, NoopSessionHook, RunError, RunInput, RunRecord,
    RunSessionHook, RunStatus, SettledRunSnapshot,
};

use crate::session_files::valid_id;
use admission::ChatAdmissionQueue;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{watch, OnceCell};

pub(super) type LoadResult = Result<Option<Arc<RunHandle>>, RunError>;
type LoadingMap = HashMap<(String, String), watch::Receiver<Option<LoadResult>>>;

/// Owns per-chat admission serialization, active runs, startup recovery, and live streams.
pub struct ProjectRuns {
    pub(super) sessions_dir: PathBuf,
    pub(super) executor: Arc<dyn RunExecutor>,
    pub(super) session_hook: Arc<dyn RunSessionHook>,
    pub(super) active: Arc<Mutex<HashMap<String, Arc<RunHandle>>>>,
    pub(super) admissions: ChatAdmissionQueue,
    pub(super) loading: Mutex<LoadingMap>,
    pub(super) stops: RunStops,
    initialized: OnceCell<()>,
    pub(super) closed: AtomicBool,
}

impl ProjectRuns {
    pub fn new(sessions_dir: PathBuf, executor: Arc<dyn RunExecutor>) -> Self {
        Self::with_session_hook(sessions_dir, executor, Arc::new(NoopSessionHook))
    }

    pub fn with_session_hook(
        sessions_dir: PathBuf,
        executor: Arc<dyn RunExecutor>,
        session_hook: Arc<dyn RunSessionHook>,
    ) -> Self {
        Self {
            sessions_dir,
            executor,
            session_hook,
            active: Arc::new(Mutex::new(HashMap::new())),
            admissions: ChatAdmissionQueue::new(),
            loading: Mutex::new(HashMap::new()),
            stops: RunStops::new(),
            initialized: OnceCell::new(),
            closed: AtomicBool::new(false),
        }
    }

    pub fn busy(&self) -> bool {
        !self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
            || self.admissions.is_busy()
    }

    pub async fn initialize(&self) -> Result<(), RunError> {
        self.initialized
            .get_or_try_init(|| self.recover_startup())
            .await
            .copied()
    }

    pub async fn admit(&self, input: RunInput) -> Result<Arc<RunHandle>, RunError> {
        self.initialize().await?;

        let _slot = self.admissions.acquire(&input.chat_id).await;

        self.start(input).await
    }

    pub async fn find(
        &self,
        chat_id: &str,
        id: Option<&str>,
    ) -> Result<Option<Arc<RunHandle>>, RunError> {
        self.initialize().await?;

        let resolved = match id {
            Some(id) => Some(id.to_owned()),
            None => self.session_hook.server_run_id(chat_id).await?,
        };

        let Some(run_id) = resolved else {
            return Ok(None);
        };

        if !valid_id(chat_id) || !valid_id(&run_id) {
            return Ok(None);
        }

        if let Some(live) = self.active_entry(chat_id) {
            if live.id() == run_id {
                return if live.wait_admitted().await {
                    Ok(Some(live))
                } else {
                    Ok(None)
                };
            }
        }

        self.load_dedup(chat_id, &run_id).await
    }

    pub async fn find_request(
        &self,
        chat_id: &str,
        request_id: &str,
    ) -> Result<Option<Arc<RunHandle>>, RunError> {
        let id = run_id(chat_id, request_id);

        self.find(chat_id, Some(&id)).await
    }

    pub fn active_request(&self, chat_id: &str, request_id: &str) -> Option<Arc<RunHandle>> {
        let run = self.active_entry(chat_id)?;

        (run.request_id() == request_id && run.is_admitted()).then_some(run)
    }

    pub fn stream(&self, run: &Arc<RunHandle>, after: usize) -> Result<RunStream, RunError> {
        if after > run.event_count() {
            return Err(RunError::bad_request(
                "invalid_cursor",
                "invalid stream cursor",
            ));
        }

        Ok(run.subscribe(after))
    }

    pub async fn stop(&self, chat_id: &str, id: &str, by_request: bool) -> Result<(), RunError> {
        let target_id = if by_request {
            self.stops.record_request_stop(chat_id, id)
        } else {
            id.to_owned()
        };

        let _guard = self.stops.track_in_flight(target_id.clone());

        if let Some(pending) = self.active_entry(chat_id) {
            if pending.id() == target_id {
                RunStops::abort_for_stop(&pending);
            }
        }

        self.admissions.wait_for(chat_id).await;

        let Some(run) = self.find(chat_id, Some(&target_id)).await? else {
            if by_request {
                return Ok(());
            }

            return Err(RunError::not_found("run_not_found", "search run not found"));
        };

        RunStops::abort_for_stop(&run);
        run.wait_done().await;

        Ok(())
    }

    pub async fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.admissions.wait_all().await;

        let runs: Vec<Arc<RunHandle>> = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();

        for run in &runs {
            run.abort(AbortReason::Shutdown);
        }

        for run in runs {
            run.wait_done().await;
        }

        self.session_hook.on_close().await;
    }
}
