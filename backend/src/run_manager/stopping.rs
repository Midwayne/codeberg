//! Stop coordination across pre-admission, pending initial publication, and live execution.
use super::abort::AbortReason;
use super::admission::run_id;
use super::executor::RunHandle;
use super::types::RunError;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

struct StopState {
    requested: HashSet<String>,
    active_stops: HashMap<String, usize>,
}

/// Coordinates Stop requests across pre-admission, initial publication (R2-5k), and execution.
pub struct RunStops {
    state: Mutex<StopState>,
}

pub struct InFlightStopGuard<'a> {
    stops: &'a RunStops,
    id: String,
}

impl Drop for InFlightStopGuard<'_> {
    fn drop(&mut self) {
        let mut guard = self.stops.state.lock().unwrap_or_else(|e| e.into_inner());
        let remaining = guard.active_stops.get(&self.id).copied().unwrap_or(1) - 1;

        if remaining > 0 {
            guard.active_stops.insert(self.id.clone(), remaining);
        } else {
            guard.active_stops.remove(&self.id);
        }
    }
}

impl RunStops {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(StopState {
                requested: HashSet::new(),
                active_stops: HashMap::new(),
            }),
        }
    }

    /// Rejects a new admission whose `request_id` was already stopped before admission.
    pub fn check(&self, id: &str) -> Result<(), RunError> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());

        if guard.requested.contains(id) {
            return Err(RunError::conflict(
                "run_stopped",
                "This submission was stopped. Send a new prompt to continue.",
            ));
        }

        Ok(())
    }

    /// Applies any stop recorded before or during initial publication to a newly admitted run.
    pub fn apply(&self, run: &RunHandle) {
        if self.is_stopped(run.id()) {
            Self::abort_for_stop(run);
        }
    }

    /// Records a pre-admission or in-flight Stop by `request_id`, returning the derived `run_id`.
    pub fn record_request_stop(&self, chat_id: &str, request_id: &str) -> String {
        let id = run_id(chat_id, request_id);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.requested.insert(id.clone());

        id
    }

    /// Tracks an active Stop call for `id` until the returned guard drops.
    pub fn track_in_flight(&self, id: String) -> InFlightStopGuard<'_> {
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let count = guard.active_stops.entry(id.clone()).or_insert(0);
            *count += 1;
        }

        InFlightStopGuard { stops: self, id }
    }

    pub fn is_stopped(&self, id: &str) -> bool {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());

        guard.requested.contains(id) || guard.active_stops.contains_key(id)
    }

    pub fn abort_for_stop(run: &RunHandle) {
        if !run.is_settled() {
            run.abort(AbortReason::Stop);
        }
    }
}

impl Default for RunStops {
    fn default() -> Self {
        Self::new()
    }
}
