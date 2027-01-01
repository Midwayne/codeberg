//! Live subagent progress handle, board notification, and stream chunk emission.

use std::sync::{Arc, Mutex};

use serde_json::json;
use tokio::sync::{mpsc, Notify};

use crate::stream_v1::UiStreamChunk;

use super::report::{activity_label, SubagentReport, SubagentStatus};

/// Incremental lifecycle event sent by a running subagent driver.
#[derive(Debug, Clone)]
pub enum ProgressEvent {
    Started { started_at: u64 },
    Step { step: usize },
    Tool { name: String, label: String },
}

/// Shared progress sink passed to a single subagent execution.
#[derive(Clone)]
pub struct SubagentProgressHandle {
    index: usize,
    tool_calls: Arc<Mutex<usize>>,
    board: Arc<ProgressBoard>,
}

impl SubagentProgressHandle {
    pub(crate) fn new(index: usize, board: Arc<ProgressBoard>) -> Self {
        Self {
            index,
            tool_calls: Arc::new(Mutex::new(0)),
            board,
        }
    }

    /// Marks the subagent as running at epoch milliseconds `started_at`.
    pub fn start(&self, started_at: u64) {
        self.board.update(self.index, |row| {
            row.status = SubagentStatus::Running;
            row.started_at = Some(started_at);
        });
    }

    /// Records the 1-based step index currently executing.
    pub fn step(&self, step: usize) {
        self.board.update(self.index, |row| {
            row.steps = Some(step);
        });
    }

    /// Increments tool call count and updates the human-readable activity label.
    pub fn tool(&self, name: &str, input: &serde_json::Value) {
        let mut count = self.tool_calls.lock().expect("tool_calls mutex poisoned");
        *count += 1;
        let current = *count;
        drop(count);

        let label = activity_label(name, input);
        self.board.update(self.index, |row| {
            row.tool_calls = current;
            row.activity = Some(label);
        });
    }
}

/// Shared snapshot table woken on every progress update.
pub(crate) struct ProgressBoard {
    items: Mutex<Vec<SubagentReport>>,
    notify: Notify,
}

impl ProgressBoard {
    pub(crate) fn new(items: Vec<SubagentReport>) -> Self {
        Self {
            items: Mutex::new(items),
            notify: Notify::new(),
        }
    }

    pub(crate) fn update(&self, index: usize, patch: impl FnOnce(&mut SubagentReport)) {
        let mut items = self.items.lock().expect("progress board mutex poisoned");

        if let Some(row) = items.get_mut(index) {
            patch(row);
        }

        drop(items);
        self.notify.notify_waiters();
    }

    pub(crate) fn replace(&self, index: usize, mut report: SubagentReport) {
        report.activity = None;
        report.started_at = None;
        self.update(index, |row| *row = report);
    }

    pub(crate) fn snapshot(&self) -> Vec<SubagentReport> {
        self.items
            .lock()
            .expect("progress board mutex poisoned")
            .clone()
    }

    pub(crate) async fn notified(&self) {
        self.notify.notified().await;
    }
}

/// Emits a preliminary `UiStreamChunk::ToolOutputAvailable` chunk onto `progress_tx`.
pub async fn emit_progress_chunk(
    progress_tx: Option<&mpsc::Sender<UiStreamChunk>>,
    tool_call_id: &str,
    results: &[SubagentReport],
) {
    let Some(tx) = progress_tx else {
        return;
    };

    let chunk = UiStreamChunk::ToolOutputAvailable {
        tool_call_id: tool_call_id.to_owned(),
        output: json!({ "results": results }),
        preliminary: Some(true),
        dynamic: None,
        provider_executed: None,
        tool_metadata: None,
        provider_metadata: None,
    };

    let _ = tx.send(chunk).await;
}
