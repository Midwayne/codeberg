//! Shared handle owning an active or settled run's durable state and signaling.
use super::abort::{AbortController, AbortReason, AbortSignal};
use super::admission::AdmissionGate;
use super::journal::RunJournalWriter;
use super::stream::{normalize_start_chunk, RunStream, StreamCursor};
use super::types::{JournalEntry, RunRecord, RunStatus, SettledRunSnapshot};
use serde_json::Value;
use std::io;
use std::sync::{Arc, RwLock};
use tokio::sync::watch;

struct RunState {
    record: RunRecord,
    events: Vec<Value>,
    tools: Vec<Value>,
    settled: bool,
}

/// Shared handle to an active or settled search run.
pub struct RunHandle {
    id: String,
    chat_id: String,
    request_id: String,
    fingerprint: String,
    journal: Arc<RunJournalWriter>,
    controller: AbortController,
    admission: AdmissionGate,
    state: RwLock<RunState>,
    cursor_tx: watch::Sender<StreamCursor>,
    done_tx: watch::Sender<bool>,
}

impl RunHandle {
    pub fn new_pending(record: RunRecord, journal: Arc<RunJournalWriter>) -> Arc<Self> {
        let (cursor_tx, _) = watch::channel(StreamCursor {
            event_count: 0,
            settled: false,
        });
        let (done_tx, _) = watch::channel(false);

        Arc::new(Self {
            id: record.id.clone(),
            chat_id: record.chat_id.clone(),
            request_id: record.request_id.clone(),
            fingerprint: record.fingerprint.clone(),
            journal,
            controller: AbortController::new(),
            admission: AdmissionGate::pending(),
            state: RwLock::new(RunState {
                record,
                events: Vec::new(),
                tools: Vec::new(),
                settled: false,
            }),
            cursor_tx,
            done_tx,
        })
    }

    pub fn from_settled(
        record: RunRecord,
        journal: Arc<RunJournalWriter>,
        events: Vec<Value>,
        tools: Vec<Value>,
    ) -> Arc<Self> {
        let (cursor_tx, _) = watch::channel(StreamCursor {
            event_count: events.len(),
            settled: true,
        });
        let (done_tx, _) = watch::channel(true);

        Arc::new(Self {
            id: record.id.clone(),
            chat_id: record.chat_id.clone(),
            request_id: record.request_id.clone(),
            fingerprint: record.fingerprint.clone(),
            journal,
            controller: AbortController::new(),
            admission: AdmissionGate::admitted(),
            state: RwLock::new(RunState {
                record,
                events,
                tools,
                settled: true,
            }),
            cursor_tx,
            done_tx,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn chat_id(&self) -> &str {
        &self.chat_id
    }

    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn journal(&self) -> &Arc<RunJournalWriter> {
        &self.journal
    }

    pub fn status(&self) -> RunStatus {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .record
            .status
    }

    pub fn record(&self) -> RunRecord {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .record
            .clone()
    }

    pub fn events(&self) -> Vec<Value> {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .events
            .clone()
    }

    pub fn event_count(&self) -> usize {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .events
            .len()
    }

    pub fn event_at(&self, index: usize) -> Option<Value> {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .events
            .get(index)
            .cloned()
    }

    pub fn tools(&self) -> Vec<Value> {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .tools
            .clone()
    }

    pub fn is_settled(&self) -> bool {
        self.state.read().unwrap_or_else(|e| e.into_inner()).settled
    }

    pub fn is_admitted(&self) -> bool {
        self.admission.is_admitted()
    }

    pub fn mark_admitted(&self) {
        self.admission.mark_admitted();
    }

    pub fn mark_discarded(&self) {
        self.admission.mark_discarded();
    }

    pub async fn wait_admitted(&self) -> bool {
        self.admission.wait_admitted().await
    }

    pub fn abort(&self, reason: AbortReason) -> bool {
        self.controller.abort(reason)
    }

    pub fn abort_signal(&self) -> AbortSignal {
        self.controller.signal()
    }

    pub fn abort_reason(&self) -> Option<AbortReason> {
        self.controller.reason()
    }

    pub fn update_record(&self, update: impl FnOnce(&mut RunRecord)) {
        let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
        update(&mut guard.record);
    }

    pub fn push_event(&self, chunk: Value) {
        let cursor = {
            let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
            guard.events.push(chunk);
            StreamCursor {
                event_count: guard.events.len(),
                settled: guard.settled,
            }
        };

        self.cursor_tx.send_replace(cursor);
    }

    pub fn push_tool(&self, tool: Value) {
        let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
        guard.tools.push(tool);
    }

    pub async fn publish_chunk(&self, mut chunk: Value) -> io::Result<()> {
        normalize_start_chunk(&mut chunk, &self.id);
        self.journal
            .append(&JournalEntry::Chunk(chunk.clone()))
            .await?;
        self.push_event(chunk);

        Ok(())
    }

    pub fn mark_settled(&self) {
        let cursor = {
            let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
            guard.settled = true;
            StreamCursor {
                event_count: guard.events.len(),
                settled: true,
            }
        };

        self.cursor_tx.send_replace(cursor);
        self.done_tx.send_replace(true);
    }

    pub async fn wait_done(&self) {
        let mut rx = self.done_tx.subscribe();
        let _ = rx.wait_for(|done| *done).await;
    }

    pub fn snapshot(&self) -> SettledRunSnapshot {
        let guard = self.state.read().unwrap_or_else(|e| e.into_inner());

        SettledRunSnapshot {
            record: guard.record.clone(),
            events: guard.events.clone(),
            tools: guard.tools.clone(),
        }
    }

    pub fn subscribe(self: &Arc<Self>, after: usize) -> RunStream {
        RunStream::new(Arc::clone(self), after, self.cursor_tx.subscribe())
    }
}
