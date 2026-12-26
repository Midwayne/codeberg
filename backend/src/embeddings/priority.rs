//! Let interactive queries overtake background indexing for the model.
//!
//! Indexing embeds many batches back to back and releases the model between
//! them, but a plain mutex gives no turn order: the indexer can take it again
//! before a waiting query wakes. Queries announce themselves here first, and
//! the indexer waits for announced queries before starting its next batch.

use crate::sync::lock;
use std::sync::{Arc, Mutex};
use std::time::Duration;

// How often a yielding indexer re-checks for queries.
const YIELD: Duration = Duration::from_millis(1);

#[derive(Default)]
pub(super) struct Priority {
    queries: Mutex<Arc<()>>,
}

impl Priority {
    /// Each query holds one reference until it releases the model.
    pub(super) fn query(&self) -> Arc<()> {
        lock(&self.queries).clone()
    }

    /// Wait for the queries already announced. Later arrivals join the next
    /// group so a steady stream cannot keep the indexer in this loop forever.
    pub(super) fn yield_to_queries(&self) {
        let waiting = {
            let mut queries = lock(&self.queries);
            if Arc::strong_count(&queries) == 1 {
                return;
            }

            std::mem::take(&mut *queries)
        };

        while Arc::strong_count(&waiting) > 1 {
            std::thread::sleep(YIELD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn overlapping_new_queries_cannot_extend_a_batch_wait_forever() {
        let priority = Arc::new(Priority::default());
        let mut turn = priority.query();
        let background = {
            let priority = priority.clone();
            std::thread::spawn(move || priority.yield_to_queries())
        };

        // Keep at least one query active, but finish each individual query.
        let start = std::time::Instant::now();
        while !background.is_finished() && start.elapsed() < Duration::from_secs(2) {
            let next = priority.query();
            drop(turn);
            turn = next;
            std::thread::sleep(Duration::from_millis(2));
        }

        let progressed = background.is_finished();
        drop(turn);
        background.join().unwrap();
        assert!(progressed);
    }
}
