//! Assign stable IDs, embed new chunks in batches, and publish vectors under
//! the cancellation lock so a stopped project never writes after removal.

use super::{parsing::Parsed, vectors, Index};
use crate::embeddings::Worker;
use crate::sync::lock;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, MutexGuard};

impl Index {
    // File and module nodes follow their definitions in the same ID sequence.
    pub(super) fn assign_ids(&mut self, parsed: &mut Parsed) {
        let mut occurrences = HashMap::new();

        for chunk in &mut parsed.chunks {
            let count = occurrences
                .entry((chunk.kind, chunk.symbol.clone()))
                .or_insert(0);
            chunk.occurrence = *count;
            *count += 1;

            self.next_id += 1;
            chunk.id = self.next_id;
        }

        for node in parsed.file.iter_mut().chain(&mut parsed.modules) {
            self.next_id += 1;
            node.id = self.next_id;
        }
    }

    pub(super) fn publication_permit(&self) -> io::Result<MutexGuard<'_, bool>> {
        let stopped = lock(&self.stopped);

        if *stopped {
            return Err(io::ErrorKind::Interrupted.into());
        }

        Ok(stopped)
    }

    /// Embed every chunk that has no vector yet. Identical bodies and cached
    /// documents cost nothing; the rest go to the model in batches, and the
    /// worker lock is released between batches so searches can interleave.
    pub(super) fn embed(&mut self) -> io::Result<()> {
        let Some(worker) = self.worker.clone() else {
            return Ok(());
        };

        let pending = self.chunks().filter(|chunk| chunk.vector.is_empty());
        let missing = lock(&worker).missing(pending.map(|chunk| chunk.body.as_str()));

        self.progress.begin("", "embedding", missing.len());

        for group in missing.chunks(Worker::batch_size()?) {
            if *lock(&self.stopped) {
                return Err(io::ErrorKind::Interrupted.into());
            }

            lock(&worker).embed_batch(group)?;
            self.progress.advance(group.len());
        }

        self.attach_vectors(&worker)
    }

    // Every body is cached now, so this only copies vectors into the chunks.
    fn attach_vectors(&mut self, worker: &std::sync::Mutex<Worker>) -> io::Result<()> {
        let mut worker = lock(worker);

        for source in self.files.values_mut() {
            if source.chunks.iter().all(|chunk| !chunk.vector.is_empty()) {
                continue;
            }

            for chunk in &mut Arc::make_mut(source).chunks {
                if chunk.vector.is_empty() {
                    chunk.vector = worker.document(&chunk.body)?;
                }
            }
        }

        Ok(())
    }

    /// Update the vector index with only the chunks that changed since `previous`.
    pub(super) fn publish_vectors(
        &mut self,
        previous: &Index,
        namespace: &vectors::Namespace,
    ) -> io::Result<()> {
        let Some(worker) = self.worker.clone() else {
            return Ok(());
        };

        self.progress.begin("", "finalizing", 0);
        let dimensions = lock(&worker).dimension();
        let permit = self.publication_permit()?;

        let neighbors = vectors::Neighbors::publish(
            previous.neighbors.as_deref(),
            self,
            namespace,
            dimensions,
        )?;
        lock(&worker).cache.save()?;
        drop(permit);

        self.neighbors = neighbors;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embeddings::WorkerConfig;
    use crate::index::watch::Changes;
    use crate::workspace::Repo;
    use std::{fs, sync::Mutex};

    #[test]
    fn an_edit_embeds_only_new_bodies_in_one_batch_and_updates_the_same_engine() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let calls = root.join("calls.log");
        std::env::set_var("CBERG_TEST_EMBED_LOG", root.join("texts.log"));
        std::env::set_var("CBERG_TEST_EMBED_CALLS", &calls);

        fs::write(root.join("a.rs"), "fn a() {}\nfn b() {}").unwrap();
        fs::write(root.join("c.rs"), "fn c() {}").unwrap();
        let repos = [Repo {
            key: "app".into(),
            root: root.clone(),
        }];
        let namespace = vectors::Namespace::new(None, &repos);
        let config = WorkerConfig {
            cache: None,
            python: "python3".into(),
            script: concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/embed_log_worker.py"
            )
            .into(),
            backend: "mlx".into(),
            model: "fixture".into(),
        };

        let empty = Index::default();
        let mut first = empty
            .scan(&repos, &Changes::everything(), None, false)
            .unwrap();
        first.worker = Some(Arc::new(Mutex::new(Worker::start(config).unwrap())));
        first.embed().unwrap();
        first.publish_vectors(&empty, &namespace).unwrap();

        fs::write(root.join("a.rs"), "fn a() {}\nfn d() {}\nfn e() {}").unwrap();
        let changes = Changes::of([root.join("a.rs")]);
        let mut next = first.scan(&repos, &changes, None, false).unwrap();
        next.embed().unwrap();
        next.publish_vectors(&first, &namespace).unwrap();

        // The unchanged body is cached; two new bodies go out in one call.
        let log = fs::read_to_string(calls).unwrap();
        assert_eq!(log.lines().last(), Some("2 0"), "{log}");

        let (old, new) = (first.neighbors.unwrap(), next.neighbors.clone().unwrap());
        assert!(new.shares_engine(&old));
        assert_eq!(next.chunks().count(), 4);
        assert!(next.chunks().all(|chunk| !chunk.vector.is_empty()));
    }
}
