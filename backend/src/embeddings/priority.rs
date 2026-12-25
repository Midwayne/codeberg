//! Let interactive queries overtake background indexing for the model.
//!
//! Indexing embeds many batches back to back and releases the model between
//! them, but a plain mutex gives no turn order: the indexer can take it again
//! before a waiting query wakes. Queries announce themselves here first, and
//! the indexer waits for announced queries before starting its next batch.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

// How often a yielding indexer re-checks for queries.
const YIELD: Duration = Duration::from_millis(1);

#[derive(Default)]
pub(super) struct Priority {
    queries: AtomicUsize,
}

/// Marks one query as waiting for, or using, the model.
pub(super) struct Turn<'a>(&'a Priority);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.queries.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Priority {
    /// Announce a query until the returned turn is dropped.
    pub(super) fn query(&self) -> Turn<'_> {
        self.queries.fetch_add(1, Ordering::AcqRel);

        Turn(self)
    }

    /// Background work calls this before each batch.
    pub(super) fn yield_to_queries(&self) {
        while self.queries.load(Ordering::Acquire) > 0 {
            std::thread::sleep(YIELD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn background_work_waits_until_announced_queries_finish() {
        let priority = Arc::new(Priority::default());
        let turn = priority.query();

        let background = {
            let priority = priority.clone();
            std::thread::spawn(move || priority.yield_to_queries())
        };

        std::thread::sleep(Duration::from_millis(30));
        assert!(!background.is_finished());

        drop(turn);
        background.join().unwrap();
    }
}
