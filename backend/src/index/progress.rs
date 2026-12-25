//! Indexing progress shared with `/health`, so the UI can show a meter.

use crate::sync::lock;
use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Progress(Mutex<Option<Report>>);

#[derive(Clone, Serialize)]
struct Report {
    repo: String,
    phase: &'static str,
    completed: usize,
    total: usize,
}

impl Progress {
    /// Start a phase. A zero total means the amount of work is still unknown.
    pub(super) fn begin(&self, repo: &str, phase: &'static str, total: usize) {
        *lock(&self.0) = Some(Report {
            repo: repo.to_owned(),
            phase,
            completed: 0,
            total,
        });
    }

    pub(super) fn advance(&self, count: usize) {
        if let Some(report) = lock(&self.0).as_mut() {
            report.completed += count;
        }
    }

    pub(super) fn clear(&self) {
        *lock(&self.0) = None;
    }

    pub(crate) fn report(&self) -> Option<Value> {
        let report = lock(&self.0).clone()?;
        serde_json::to_value(report).ok()
    }
}
