//! Multi-subscriber watch-backed cursor stream and start-chunk normalization.
use super::handle::RunHandle;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StreamCursor {
    pub(super) event_count: usize,
    pub(super) settled: bool,
}

pub fn normalize_start_chunk(chunk: &mut Value, run_id: &str) {
    let Some(object) = chunk.as_object_mut() else {
        return;
    };

    if object.get("type").and_then(Value::as_str) != Some("start") {
        return;
    }

    let missing_id = match object.get("messageId") {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => value.is_empty(),
        Some(_) => false,
    };

    if missing_id {
        object.insert("messageId".into(), Value::String(run_id.to_owned()));
    }
}

/// Independent subscriber stream over a run's durable event log from cursor `after`.
/// Dropping a `RunStream` releases only the subscription, never cancelling the run.
pub struct RunStream {
    run: Arc<RunHandle>,
    cursor: usize,
    rx: watch::Receiver<StreamCursor>,
}

impl RunStream {
    pub(super) fn new(
        run: Arc<RunHandle>,
        cursor: usize,
        rx: watch::Receiver<StreamCursor>,
    ) -> Self {
        Self { run, cursor, rx }
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub async fn next(&mut self) -> Option<Value> {
        loop {
            let _ = *self.rx.borrow_and_update();

            if let Some(chunk) = self.run.event_at(self.cursor) {
                self.cursor += 1;
                return Some(chunk);
            }

            if self.run.is_settled() {
                return None;
            }

            if self.rx.changed().await.is_err() {
                if let Some(chunk) = self.run.event_at(self.cursor) {
                    self.cursor += 1;
                    return Some(chunk);
                }

                return None;
            }
        }
    }

    pub async fn collect_all(mut self) -> Vec<Value> {
        let mut events = Vec::new();

        while let Some(chunk) = self.next().await {
            events.push(chunk);
        }

        events
    }
}
