//! Busy write-gate coordinating ordinary writes, resource locks, and bulk cleanup (R2-3b).
use super::error::SessionError;
use std::fmt;
use std::sync::{Arc, Mutex};

const BUSY_MESSAGE: &str = "Codeberg is busy. Retry after current writes finish.";

type SearchingFn = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Default)]
struct GateState {
    active_writes: usize,
    cleanup_active: bool,
    resources_busy: usize,
}

struct GateInner {
    state: Mutex<GateState>,
    searching: SearchingFn,
}

/// Coordinates concurrent ordinary session writes against exclusive bulk cleanup
/// and resource maintenance operations.
#[derive(Clone)]
pub struct WriteGate {
    inner: Arc<GateInner>,
}

impl Default for WriteGate {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for WriteGate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.lock_state();
        f.debug_struct("WriteGate")
            .field("active_writes", &state.active_writes)
            .field("cleanup_active", &state.cleanup_active)
            .field("resources_busy", &state.resources_busy)
            .finish()
    }
}

impl WriteGate {
    pub fn new() -> Self {
        Self::with_searching(|| false)
    }

    pub fn with_searching(searching: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            inner: Arc::new(GateInner {
                state: Mutex::new(GateState::default()),
                searching: Arc::new(searching),
            }),
        }
    }

    pub fn busy(&self) -> bool {
        let state = self.lock_state();
        state.active_writes > 0 || state.cleanup_active || state.resources_busy > 0
    }

    pub fn active_writes(&self) -> usize {
        self.lock_state().active_writes
    }

    pub fn cleanup_active(&self) -> bool {
        self.lock_state().cleanup_active
    }

    pub fn resources_busy(&self) -> bool {
        self.lock_state().resources_busy > 0
    }

    /// Acquires an ordinary write permit. Multiple ordinary writes may run
    /// concurrently unless bulk cleanup or a resource update is in progress.
    pub fn try_acquire_write(&self) -> Result<WriteGuard, SessionError> {
        let mut state = self.lock_state();

        if state.cleanup_active || state.resources_busy > 0 {
            return Err(SessionError::Busy(BUSY_MESSAGE.to_owned()));
        }

        state.active_writes += 1;

        Ok(WriteGuard {
            inner: Arc::clone(&self.inner),
        })
    }

    /// Acquires an exclusive bulk-cleanup permit. Rejected while any ordinary
    /// write, resource operation, active search run, or another cleanup runs.
    pub fn try_acquire_cleanup(&self) -> Result<CleanupGuard, SessionError> {
        let mut state = self.lock_state();

        if state.active_writes > 0
            || state.cleanup_active
            || state.resources_busy > 0
            || (self.inner.searching)()
        {
            return Err(SessionError::Busy(BUSY_MESSAGE.to_owned()));
        }

        state.cleanup_active = true;

        Ok(CleanupGuard {
            inner: Arc::clone(&self.inner),
        })
    }

    /// Acquires an exclusive resource-maintenance permit (e.g., store migration).
    pub fn try_acquire_resource(&self) -> Result<ResourceGuard, SessionError> {
        let mut state = self.lock_state();

        if state.active_writes > 0 || state.cleanup_active || state.resources_busy > 0 {
            return Err(SessionError::Busy(BUSY_MESSAGE.to_owned()));
        }

        state.resources_busy += 1;

        Ok(ResourceGuard {
            inner: Arc::clone(&self.inner),
        })
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct WriteGuard {
    inner: Arc<GateInner>,
}

impl fmt::Debug for WriteGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WriteGuard")
    }
}

impl Drop for WriteGuard {
    fn drop(&mut self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.active_writes = state.active_writes.saturating_sub(1);
    }
}

pub struct CleanupGuard {
    inner: Arc<GateInner>,
}

impl fmt::Debug for CleanupGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CleanupGuard")
    }
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.cleanup_active = false;
    }
}

pub struct ResourceGuard {
    inner: Arc<GateInner>,
}

impl fmt::Debug for ResourceGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ResourceGuard")
    }
}

impl Drop for ResourceGuard {
    fn drop(&mut self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.resources_busy = state.resources_busy.saturating_sub(1);
    }
}
