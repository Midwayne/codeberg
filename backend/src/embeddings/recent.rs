//! Recently embedded queries. Agents often repeat or retry a query, and a
//! hit skips the model entirely, including while it is busy indexing.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

const CAPACITY: usize = 256;

#[derive(Default)]
pub(super) struct Recent {
    vectors: HashMap<String, Arc<[f32]>>,
    // Least recently used first. A hit moves its query to the back.
    order: VecDeque<String>,
}

impl Recent {
    pub(super) fn get(&mut self, query: &str) -> Option<Arc<[f32]>> {
        let vector = self.vectors.get(query)?.clone();
        self.touch(query);

        Some(vector)
    }

    pub(super) fn insert(&mut self, query: &str, vector: Arc<[f32]>) {
        if self.vectors.insert(query.to_owned(), vector).is_some() {
            self.touch(query);
            return;
        }

        self.order.push_back(query.to_owned());

        if self.order.len() > CAPACITY {
            if let Some(oldest) = self.order.pop_front() {
                self.vectors.remove(&oldest);
            }
        }
    }

    fn touch(&mut self, query: &str) {
        if let Some(position) = self.order.iter().position(|known| known == query) {
            if let Some(entry) = self.order.remove(position) {
                self.order.push_back(entry);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_recently_used_query_is_evicted_first() {
        let mut recent = Recent::default();
        let vector: Arc<[f32]> = Arc::from([1.0]);

        for n in 0..CAPACITY {
            recent.insert(&n.to_string(), vector.clone());
        }

        assert!(recent.get("0").is_some());
        recent.insert("new", vector);

        assert!(recent.get("0").is_some());
        assert!(recent.get("1").is_none());
        assert_eq!(recent.vectors.len(), CAPACITY);
    }
}
