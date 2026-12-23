//! Batch inference, normalization, caching, and idle eviction.
mod cache;
mod config;
mod deadline;
#[cfg(feature = "onnx")]
mod onnx;
mod process;

use cache::Cache;
pub use config::WorkerConfig;
use process::Process;
use sha2::{Digest, Sha256};
use std::io;

/// Stop model subprocesses before the runtime exits, even during initial indexing.
pub fn shutdown_workers() {
    deadline::shutdown_workers()
}

pub struct Worker {
    config: WorkerConfig,
    pub cache: Cache,
    runtime: Option<Runtime>,
    dim: usize,
    last: std::time::Instant,
    idle: u64,
}

impl Worker {
    pub fn start(config: WorkerConfig) -> io::Result<Self> {
        let mut identity = format!("{}\0{}\0{}", config.backend, config.model, config.script);
        for path in [&config.model, &config.script] {
            if let Ok(m) = std::fs::metadata(path) {
                identity.push_str(&format!("{:?}:{}", m.modified(), m.len()));
            }
        }
        let runtime = Runtime::open(&config)?;
        let dim = runtime.dimension();
        let idle = std::env::var("CBERG_EMBED_IDLE_SECONDS")
            .ok()
            .filter(|v| !v.is_empty())
            .map_or(Ok(300), |v| v.parse::<u64>())
            .map_err(io::Error::other)?;
        if idle > 86400 {
            return Err(io::Error::other("invalid CBERG_EMBED_IDLE_SECONDS"));
        }
        let cache = Cache::open(config.cache.clone(), &identity, dim);
        Ok(Self {
            config,
            runtime: Some(runtime),
            dim,
            cache,
            last: std::time::Instant::now(),
            idle,
        })
    }

    pub fn dimension(&self) -> usize {
        self.dim
    }

    pub fn unload_idle(&mut self) {
        if self.idle != 0 && self.last.elapsed().as_secs() >= self.idle {
            self.runtime = None
        }
    }

    pub fn document(&mut self, text: &str) -> io::Result<std::sync::Arc<[f32]>> {
        let key = Sha256::digest(text.as_bytes()).into();
        if let Some(values) = self.cache.get(&key) {
            return Ok(values);
        }
        let values: std::sync::Arc<[f32]> = self.embed(text, false)?.into();
        self.cache.insert(key, values.clone());
        Ok(values)
    }

    pub fn prefill<'a>(
        &mut self,
        texts: impl Iterator<Item = &'a str>,
        stopped: &std::sync::Mutex<bool>,
    ) -> io::Result<()> {
        let size = std::env::var("CBERG_EMBED_BATCH")
            .ok()
            .filter(|s| !s.is_empty())
            .map_or(Ok(16), |s| s.parse::<usize>())
            .map_err(io::Error::other)?;
        if !(1..=1024).contains(&size) {
            return Err(io::Error::other("invalid CBERG_EMBED_BATCH"));
        }
        let mut seen = std::collections::HashSet::new();
        let mut missing = Vec::new();
        for text in texts {
            let key: [u8; 32] = Sha256::digest(text.as_bytes()).into();
            if seen.insert(key) && self.cache.get(&key).is_none() {
                missing.push((key, text))
            }
        }
        missing.sort_by_key(|(_, text)| text.len());
        for group in missing.chunks(size) {
            if *stopped.lock().unwrap() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let inputs: Vec<_> = group.iter().map(|(_, text)| *text).collect();
            let vectors = self.batch(&inputs, false)?;
            for ((key, _), vector) in group.iter().zip(vectors) {
                self.cache.insert(*key, vector.into());
            }
        }
        Ok(())
    }

    pub fn embed(&mut self, text: &str, query: bool) -> io::Result<Vec<f32>> {
        self.batch(&[text], query)?
            .pop()
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    fn batch(&mut self, texts: &[&str], query: bool) -> io::Result<Vec<Vec<f32>>> {
        // Reuse a runtime only after a complete, valid response. A malformed
        // batch may leave the worker out of sync with its input stream.
        let mut runtime = match self.runtime.take() {
            Some(runtime) => runtime,
            None => Runtime::open(&self.config)?,
        };
        if runtime.dimension() != self.dim {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let mut rows = match &mut runtime {
            Runtime::Process(p) => p.batch(texts, query),
            #[cfg(feature = "onnx")]
            Runtime::Onnx(m, _) => m.batch(texts),
        }?;

        if rows.len() != texts.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for values in &mut rows {
            if values.len() != self.dim {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let norm = values.iter().map(|x| x * x).sum::<f32>().sqrt();
            if !norm.is_finite() || norm == 0.0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            for value in values {
                *value /= norm
            }
        }
        self.last = std::time::Instant::now();
        self.runtime = Some(runtime);
        Ok(rows)
    }
}

enum Runtime {
    Process(Process),
    #[cfg(feature = "onnx")]
    Onnx(Box<onnx::Model>, usize),
}

impl Runtime {
    fn open(config: &WorkerConfig) -> io::Result<Self> {
        #[cfg(feature = "onnx")]
        if config.backend == "onnx" {
            let mut model = std::panic::catch_unwind(|| onnx::Model::load(&config.model))
                .map_err(|_| {
                    io::Error::other("cannot load ONNX Runtime, check ORT_DYLIB_PATH")
                })??;
            let dim = model.batch(&["code"])?[0].len();
            return Ok(Self::Onnx(Box::new(model), dim));
        }
        Ok(Self::Process(Process::start(config.clone())?))
    }
    fn dimension(&self) -> usize {
        match self {
            Self::Process(p) => p.dim,
            #[cfg(feature = "onnx")]
            Self::Onnx(_, dim) => *dim,
        }
    }
}

#[cfg(test)]
mod tests;
