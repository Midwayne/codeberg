//! Per-turn optimistic-concurrency retry budget matching `agent/src/core/canvas/recovery.ts`.

use serde_json::{json, Value};

const MAX_CONFLICTS: usize = 3;
const STOP_MESSAGE: &str = "Stop canvas mutations for this turn. Keep the saved drawing and continue in text; briefly explain that concurrent edits prevented saving.";

/// Tracks revision conflicts within one agent turn to prevent infinite retry loops.
#[derive(Debug, Default, Clone)]
pub struct CanvasRecovery {
    conflicts: usize,
}

impl CanvasRecovery {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a structured error payload if retries are exhausted or `revision` is missing.
    pub fn mutation_problem(&self, revision: Option<u64>) -> Option<Value> {
        if self.conflicts >= MAX_CONFLICTS {
            return Some(json!({
                "error": "Canvas kept changing. Your saved edits are preserved.",
                "code": "CANVAS_RETRY_LIMIT",
                "retryable": false,
                "applied": false,
                "recovery": STOP_MESSAGE,
            }));
        }

        if revision.is_none() {
            return Some(json!({
                "error": "Read canvas_get and supply its revision before changing the canvas.",
                "code": "CANVAS_REVISION_REQUIRED",
                "applied": false,
            }));
        }

        None
    }

    /// Record a revision conflict and return the structured recovery payload.
    pub fn record_conflict(&mut self, expected_revision: u64, current_revision: u64) -> Value {
        self.conflicts += 1;
        let retryable = self.conflicts < MAX_CONFLICTS;

        json!({
            "error": if retryable {
                "Canvas changed before this edit could be saved."
            } else {
                "Canvas kept changing. Your saved edits are preserved."
            },
            "code": "CANVAS_REVISION_CONFLICT",
            "status": 409,
            "applied": false,
            "retryable": retryable,
            "expectedRevision": expected_revision,
            "currentRevision": current_revision,
            "recovery": if retryable {
                "Read canvas_get again, inspect all affected elements and connections, and rebuild only the changes still needed around the latest user edits. Do not just replace the revision or replay a stale patch."
            } else {
                STOP_MESSAGE
            },
        })
    }
}
