//! Coordinate the model, the document cache and recent queries so that
//! searches stay responsive while indexing embeds in the background.
//!
//! Each part has its own lock: inference holds only the worker, cache reads
//! and writes hold only the cache, and a repeated query holds neither.

use super::cache::Cache;
use super::priority::Priority;
use super::recent::Recent;
use super::runtime::Task;
use super::worker::Worker;
use super::{config, DocumentKey, WorkerConfig};
use crate::sync::lock;
use std::collections::HashSet;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub struct Embedder {
    dim: usize,
    worker: Mutex<Worker>,
    cache: Mutex<Cache>,
    recent: Mutex<Recent>,
    priority: Priority,
    warming: AtomicBool,
}

impl Embedder {
    pub fn start(config: WorkerConfig) -> io::Result<Self> {
        let identity = config.cache_identity();
        let path = config.cache.clone();
        let worker = Worker::start(config)?;
        let dim = worker.dimension();

        Ok(Self {
            dim,
            worker: Mutex::new(worker),
            cache: Mutex::new(Cache::open(path, &identity, dim)),
            recent: Mutex::default(),
            priority: Priority::default(),
            warming: AtomicBool::new(false),
        })
    }

    pub fn dimension(&self) -> usize {
        self.dim
    }

    /// Rows per inference call (`CBERG_EMBED_BATCH`).
    pub fn batch_size() -> io::Result<usize> {
        config::batch_size()
    }

    /// The document cache, for attaching vectors and saving.
    pub fn cache(&self) -> MutexGuard<'_, Cache> {
        lock(&self.cache)
    }

    /// Distinct texts without a cached vector, shortest first so each batch
    /// pads little. Identical bodies are embedded once.
    pub fn missing<'a>(
        &self,
        texts: impl Iterator<Item = (&'a str, &'a DocumentKey)>,
    ) -> Vec<(DocumentKey, &'a str)> {
        let cache = self.cache();
        let mut seen = HashSet::new();
        let mut missing = Vec::new();

        for (text, key) in texts {
            if seen.insert(key) && cache.get(key).is_none() {
                missing.push((*key, text));
            }
        }

        drop(cache);

        missing.sort_by_key(|(_, text)| text.len());
        missing
    }

    /// Embed one group from `missing` and cache every row. Waiting queries
    /// use the model first.
    pub fn embed_batch(&self, group: &[(DocumentKey, &str)]) -> io::Result<()> {
        let texts: Vec<_> = group.iter().map(|(_, text)| *text).collect();

        self.priority.yield_to_queries();
        let rows = lock(&self.worker).infer(&texts, Task::Document)?;

        let mut cache = self.cache();
        for ((key, _), row) in group.iter().zip(rows) {
            cache.insert(*key, row.into());
        }

        Ok(())
    }

    pub fn query(&self, text: &str) -> io::Result<Arc<[f32]>> {
        if let Some(vector) = lock(&self.recent).get(text) {
            return Ok(vector);
        }

        let turn = self.priority.query();
        let row = lock(&self.worker)
            .infer(&[text], Task::Query)?
            .pop()
            .ok_or(io::ErrorKind::InvalidData)?;
        drop(turn);

        let vector: Arc<[f32]> = row.into();
        lock(&self.recent).insert(text, vector.clone());

        Ok(vector)
    }

    /// Release an idle model unless it is in use.
    pub fn unload_idle(&self) {
        if let Ok(mut worker) = self.worker.try_lock() {
            worker.unload_idle();
        }
    }

    /// Reload an idle-unloaded model in the background, so the next search
    /// after a pause does not wait for it.
    pub fn warm(self: &Arc<Self>) {
        let unloaded = self.worker.try_lock().is_ok_and(|worker| !worker.loaded());

        if !unloaded || self.warming.swap(true, Ordering::AcqRel) {
            return;
        }

        let embedder = self.clone();
        let spawned = std::thread::Builder::new()
            .name("embedding-warm".into())
            .spawn(move || {
                if let Err(error) = lock(&embedder.worker).load() {
                    eprintln!("Could not reload the embedding model: {error}");
                }

                embedder.warming.store(false, Ordering::Release);
            });

        if spawned.is_err() {
            self.warming.store(false, Ordering::Release);
        }
    }

    #[cfg(test)]
    pub(super) fn worker(&self) -> MutexGuard<'_, Worker> {
        lock(&self.worker)
    }
}
