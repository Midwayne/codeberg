//! Internal admission start, deduplicated disk loading, and startup recovery for ProjectRuns.
use super::abort::AbortReason;
use super::admission::{persist_admission, request_fingerprint, run_id};
use super::executor::{execute_run, RunHandle};
use super::journal::RunJournalWriter;
use super::recovery_scan::{read_checkpoint_status, scan_and_recover_runs};
use super::types::{now_ms, JournalEntry, MessageRefs, RunError, RunInput, RunRecord, RunStatus};
use super::{LoadResult, ProjectRuns};
use crate::run_replay::recover_run;
use crate::session_files::valid_id;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::sync::watch;

impl ProjectRuns {
    pub(super) async fn start(&self, mut input: RunInput) -> Result<Arc<RunHandle>, RunError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(RunError::service_unavailable(
                "service_stopping",
                "search service is stopping",
            ));
        }

        if !valid_id(&input.chat_id) || !valid_id(&input.request_id) {
            return Err(RunError::bad_request(
                "invalid_id",
                "invalid chat or request id",
            ));
        }

        let id = run_id(&input.chat_id, &input.request_id);
        let fingerprint = request_fingerprint(&input)?;

        if let Some(existing) = self.find(&input.chat_id, Some(&id)).await? {
            if existing.fingerprint() != fingerprint {
                return Err(RunError::conflict(
                    "fingerprint_mismatch",
                    "request id reused with different messages",
                ));
            }

            return Ok(existing);
        }

        if self.active_entry(&input.chat_id).is_some() {
            return Err(RunError::conflict(
                "chat_busy",
                "This chat has an active search. Reconnect or stop it first.",
            ));
        }

        self.session_hook.validate_and_restore(&mut input).await?;
        self.stops.check(&id)?;

        let journal = Arc::new(RunJournalWriter::new(self.run_dir(&input.chat_id, &id)));
        let mut record = build_initial_record(&input, id.clone(), fingerprint);

        let run = RunHandle::new_pending(record.clone(), Arc::clone(&journal));
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(input.chat_id.clone(), Arc::clone(&run));

        if let Err(error) =
            persist_admission(&journal, self.session_hook.as_ref(), &mut record).await
        {
            self.remove_active(&input.chat_id, &id);
            run.mark_discarded();

            return Err(error);
        }

        run.update_record(|current| {
            current.message_refs = record.message_refs;
        });
        run.mark_admitted();

        self.stops.apply(&run);
        if self.closed.load(Ordering::SeqCst) {
            run.abort(AbortReason::Shutdown);
        }

        self.spawn_run_task(input.chat_id, id, Arc::clone(&run));

        Ok(run)
    }

    pub(super) async fn load_dedup(&self, chat_id: &str, run_id: &str) -> LoadResult {
        let key = (chat_id.to_owned(), run_id.to_owned());
        let existing = self
            .loading
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned();

        if let Some(mut rx) = existing {
            let _ = rx.wait_for(Option::is_some).await;
            let loaded = rx.borrow().clone();

            return loaded.unwrap_or_else(|| {
                Err(RunError::internal("load_cancelled", "run load cancelled"))
            });
        }

        let (tx, rx) = watch::channel(None);
        self.loading
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone(), rx);

        let result = self.read_or_recover(chat_id, run_id).await;
        tx.send_replace(Some(result.clone()));

        self.loading
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);

        result
    }

    pub(super) async fn recover_startup(&self) -> Result<(), RunError> {
        let root = self.sessions_dir.clone();
        let now = now_ms();

        let recovered = tokio::task::spawn_blocking(move || scan_and_recover_runs(&root, now))
            .await
            .map_err(|error| RunError::internal("recovery_panic", error.to_string()))??;

        for (chat_id, run_id) in recovered {
            if let Some(run) = self.read_or_recover(&chat_id, &run_id).await? {
                let snapshot = run.snapshot();
                let _ = self.session_hook.on_run_settled(&snapshot).await;
            }
        }

        Ok(())
    }

    pub(super) fn active_entry(&self, chat_id: &str) -> Option<Arc<RunHandle>> {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(chat_id)
            .cloned()
    }

    fn spawn_run_task(&self, chat_id: String, id: String, run: Arc<RunHandle>) {
        let active = Arc::clone(&self.active);
        let executor = Arc::clone(&self.executor);
        let session_hook = Arc::clone(&self.session_hook);

        tokio::spawn(async move {
            execute_run(run, executor, session_hook, move || {
                let mut guard = active.lock().unwrap_or_else(|e| e.into_inner());
                if guard.get(&chat_id).is_some_and(|entry| entry.id() == id) {
                    guard.remove(&chat_id);
                }
            })
            .await;
        });
    }

    async fn read_or_recover(&self, chat_id: &str, run_id: &str) -> LoadResult {
        let dir = self.run_dir(chat_id, run_id);
        let Some(status) = read_checkpoint_status(&dir).await? else {
            return Ok(None);
        };

        if status == "running" {
            let root = self.sessions_dir.clone();
            let chat = chat_id.to_owned();
            let run = run_id.to_owned();
            let now = now_ms();

            tokio::task::spawn_blocking(move || recover_run(&root, &chat, &run, now))
                .await
                .map_err(|error| RunError::internal("recovery_panic", error.to_string()))??;
        }

        let journal = Arc::new(RunJournalWriter::new(dir));
        let Some(stored) = journal.read().await? else {
            return Ok(None);
        };

        let mut events = Vec::new();
        let mut tools = Vec::new();

        for entry in stored.entries {
            match entry {
                JournalEntry::Chunk(chunk) => events.push(chunk),
                JournalEntry::Tool(fields) => tools.push(Value::Object(fields)),
            }
        }

        Ok(Some(RunHandle::from_settled(
            stored.record,
            journal,
            events,
            tools,
        )))
    }

    fn remove_active(&self, chat_id: &str, id: &str) {
        let mut guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if guard.get(chat_id).is_some_and(|entry| entry.id() == id) {
            guard.remove(chat_id);
        }
    }

    fn run_dir(&self, chat_id: &str, run_id: &str) -> PathBuf {
        self.sessions_dir.join(".runs").join(chat_id).join(run_id)
    }
}

fn build_initial_record(input: &RunInput, id: String, fingerprint: String) -> RunRecord {
    RunRecord {
        id,
        chat_id: input.chat_id.clone(),
        request_id: input.request_id.clone(),
        fingerprint,
        status: RunStatus::Running,
        created_at: now_ms(),
        finished_at: None,
        error: None,
        selection: input.selection.clone(),
        trigger: input.trigger.clone(),
        messages: Some(input.messages.clone()),
        message_refs: MessageRefs::Absent,
        extra: Map::new(),
    }
}
