//! Assign stable IDs within a snapshot and publish vectors under the cancellation lock.

use super::{parsing::Parsed, vectors, Index};
use crate::embeddings::{Worker, WorkerConfig};
use crate::workspace::Repo;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

impl Index {
    // File nodes follow their definitions in the same ID sequence.
    pub(super) fn assign_ids_and_vectors(&mut self, parsed: &mut Parsed) -> io::Result<()> {
        let mut occurrences = HashMap::new();

        for chunk in &mut parsed.chunks {
            let count = occurrences
                .entry((chunk.kind, chunk.symbol.clone()))
                .or_insert(0);
            chunk.occurrence = *count;
            *count += 1;

            self.next_id += 1;
            chunk.id = self.next_id;

            if let Some(worker) = &self.worker {
                chunk.vector = worker.lock().unwrap().document(&chunk.body)?;
            }
        }

        if let Some(file) = &mut parsed.file {
            self.next_id += 1;
            file.id = self.next_id;
        }

        Ok(())
    }

    fn publication_permit(&self) -> io::Result<MutexGuard<'_, bool>> {
        let stopped = self.stopped.lock().unwrap();

        if *stopped {
            return Err(io::ErrorKind::Interrupted.into());
        }

        Ok(stopped)
    }

    fn same_sources(&self, next: &Self) -> bool {
        self.next_id == next.next_id
            && self.files.len() == next.files.len()
            && self.files.iter().all(|(path, source)| {
                next.files
                    .get(path)
                    .is_some_and(|other| Arc::ptr_eq(other, source))
            })
    }

    pub(super) fn publish_vectors(&self, next: &mut Self, repos: &[Repo]) -> io::Result<()> {
        let Some(worker) = &self.worker else {
            return Ok(());
        };

        let _permit = self.publication_permit()?;

        next.neighbors = if self.same_sources(next) && self.neighbors.is_some() {
            self.neighbors.clone()
        } else {
            let dimensions = worker.lock().unwrap().dimension();
            vectors::Neighbors::build(next, repos, dimensions)?
        };

        worker.lock().unwrap().cache.save()
    }

    pub(super) fn embed_initial(
        mut self,
        repos: &[Repo],
        config: WorkerConfig,
    ) -> io::Result<Self> {
        let mut worker = Worker::start(config)?;
        let texts = self.chunks().map(|chunk| chunk.body.as_str());
        worker.prefill(texts, &self.stopped)?;

        for source in self.files.values_mut() {
            if *self.stopped.lock().unwrap() {
                return Err(io::ErrorKind::Interrupted.into());
            }

            for chunk in &mut Arc::make_mut(source).chunks {
                chunk.vector = worker.document(&chunk.body)?;
            }
        }

        let permit = self.publication_permit()?;
        let neighbors = vectors::Neighbors::build(&self, repos, worker.dimension())?;
        worker.cache.save()?;
        drop(permit);

        self.neighbors = neighbors;
        self.worker = Some(Arc::new(Mutex::new(worker)));

        Ok(self)
    }
}
