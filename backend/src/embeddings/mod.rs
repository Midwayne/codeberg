//! Coordinate inference, document caching, and idle eviction.

mod cache;
mod config;
mod deadline;
#[cfg(feature = "onnx")]
mod onnx;
mod process;
mod runtime;

#[cfg(test)]
mod tests;

use cache::Cache;
pub use config::WorkerConfig;
use runtime::{Runtime, Task};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Stop model subprocesses before the runtime exits, even during initial indexing.
pub fn shutdown_workers() {
    deadline::shutdown_workers()
}

/// Whether ONNX support is compiled in and the ONNX Runtime library loads.
/// The launcher asks before choosing the ONNX backend.
pub fn onnx_available() -> bool {
    #[cfg(feature = "onnx")]
    return onnx::runtime_loads();

    #[cfg(not(feature = "onnx"))]
    false
}

pub(crate) type DocumentKey = [u8; 32];

fn document_key(text: &str) -> DocumentKey {
    Sha256::digest(text.as_bytes()).into()
}

pub struct Worker {
    config: WorkerConfig,
    pub cache: Cache,
    runtime: Option<Runtime>,
    dim: usize,
    last: Instant,
    idle: Duration,
}

impl Worker {
    pub fn start(config: WorkerConfig) -> io::Result<Self> {
        let identity = config.cache_identity();
        let runtime = Runtime::open(&config)?;
        let dim = runtime.dimension();
        let idle = config::idle_timeout()?;
        let cache = Cache::open(config.cache.clone(), &identity, dim);

        Ok(Self {
            config,
            runtime: Some(runtime),
            dim,
            cache,
            last: Instant::now(),
            idle,
        })
    }

    pub fn dimension(&self) -> usize {
        self.dim
    }

    pub fn unload_idle(&mut self) {
        if !self.idle.is_zero() && self.last.elapsed() >= self.idle {
            self.runtime = None;
        }
    }

    pub fn document(&mut self, text: &str) -> io::Result<Arc<[f32]>> {
        let key = document_key(text);

        if let Some(values) = self.cache.get(&key) {
            return Ok(values);
        }

        let values: Arc<[f32]> = self.embed(text, Task::Document)?.into();
        self.cache.insert(key, Arc::clone(&values));

        Ok(values)
    }

    pub fn query(&mut self, text: &str) -> io::Result<Vec<f32>> {
        self.embed(text, Task::Query)
    }

    /// Rows per inference call (`CBERG_EMBED_BATCH`).
    pub fn batch_size() -> io::Result<usize> {
        config::batch_size()
    }

    /// Distinct texts without a cached vector, shortest first so each batch
    /// pads little. Identical bodies are embedded once.
    pub fn missing<'a>(&self, texts: impl Iterator<Item = &'a str>) -> Vec<(DocumentKey, &'a str)> {
        let mut seen = HashSet::new();
        let mut missing = Vec::new();

        for text in texts {
            let key = document_key(text);

            if seen.insert(key) && self.cache.get(&key).is_none() {
                missing.push((key, text));
            }
        }

        missing.sort_by_key(|(_, text)| text.len());
        missing
    }

    /// Embed one group from `missing` and cache every row.
    pub fn embed_batch(&mut self, group: &[(DocumentKey, &str)]) -> io::Result<()> {
        let inputs: Vec<_> = group.iter().map(|(_, text)| *text).collect();
        let vectors = self.batch(&inputs, Task::Document)?;

        for ((key, _), vector) in group.iter().zip(vectors) {
            self.cache.insert(*key, vector.into());
        }

        Ok(())
    }

    fn embed(&mut self, text: &str, task: Task) -> io::Result<Vec<f32>> {
        self.batch(&[text], task)?
            .pop()
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    fn batch(&mut self, texts: &[&str], task: Task) -> io::Result<Vec<Vec<f32>>> {
        // A malformed batch may leave the stream out of sync. Put the runtime
        // back only after validating every row, including after an idle reload.
        let mut runtime = match self.runtime.take() {
            Some(runtime) => runtime,
            None => Runtime::open(&self.config)?,
        };

        if runtime.dimension() != self.dim {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let rows = runtime.infer(texts, task)?;
        self.last = Instant::now();
        self.runtime = Some(runtime);

        Ok(rows)
    }
}
