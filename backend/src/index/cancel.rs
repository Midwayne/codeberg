//! Stop a project's background work without waiting for long steps.
//!
//! Long, in-memory steps (embedding, building a vector graph) poll
//! [`Cancel::check`]. Writes that must never land after a project is removed
//! (the embedding cache, the parsed snapshot, a remote vector store) hold a
//! [`Cancel::permit`]; [`Cancel::stop`] waits only for such a write to finish.

use crate::sync::lock;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

#[derive(Default)]
pub(super) struct Cancel {
    stopped: AtomicBool,
    commit: Mutex<()>,
}

/// Proof that the project was still running when a write began.
pub(super) type Permit<'a> = MutexGuard<'a, ()>;

impl Cancel {
    /// Stop future work and wait for any write already in progress.
    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);

        drop(lock(&self.commit));
    }

    pub(super) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// `Interrupted` once the project has stopped.
    pub(super) fn check(&self) -> io::Result<()> {
        if self.is_stopped() {
            return Err(io::ErrorKind::Interrupted.into());
        }

        Ok(())
    }

    /// Hold this across a write; `stop` cannot return until it is dropped.
    pub(super) fn permit(&self) -> io::Result<Permit<'_>> {
        let permit = lock(&self.commit);
        self.check()?;

        Ok(permit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn stop_waits_for_a_write_in_progress_and_refuses_later_ones() {
        let cancel = Arc::new(Cancel::default());
        let permit = cancel.permit().unwrap();

        let stopper = {
            let cancel = cancel.clone();
            std::thread::spawn(move || cancel.stop())
        };

        std::thread::sleep(Duration::from_millis(50));
        assert!(!stopper.is_finished());
        assert!(cancel.is_stopped());

        drop(permit);
        stopper.join().unwrap();

        assert!(cancel.permit().is_err());
        assert!(cancel.check().is_err());
    }
}
