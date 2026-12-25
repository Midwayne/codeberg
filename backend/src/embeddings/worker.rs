//! The model runtime: inference, idle eviction and reloading.

use super::config::{self, WorkerConfig};
use super::runtime::{Runtime, Task};
use std::io;
use std::time::{Duration, Instant};

pub(super) struct Worker {
    config: WorkerConfig,
    runtime: Option<Runtime>,
    dim: usize,
    last: Instant,
    idle: Duration,
}

impl Worker {
    pub(super) fn start(config: WorkerConfig) -> io::Result<Self> {
        let runtime = Runtime::open(&config)?;

        Ok(Self {
            dim: runtime.dimension(),
            idle: config::idle_timeout()?,
            runtime: Some(runtime),
            last: Instant::now(),
            config,
        })
    }

    pub(super) fn dimension(&self) -> usize {
        self.dim
    }

    pub(super) fn loaded(&self) -> bool {
        self.runtime.is_some()
    }

    /// Release the model after `CBERG_EMBED_IDLE_SECONDS` without inference.
    pub(super) fn unload_idle(&mut self) {
        if !self.idle.is_zero() && self.last.elapsed() >= self.idle {
            self.runtime = None;
        }
    }

    /// Load the model ahead of the next request, after an idle unload.
    pub(super) fn load(&mut self) -> io::Result<()> {
        if self.runtime.is_none() {
            self.runtime = Some(self.open()?);
            self.last = Instant::now();
        }

        Ok(())
    }

    pub(super) fn infer(&mut self, texts: &[&str], task: Task) -> io::Result<Vec<Vec<f32>>> {
        // A malformed batch may leave the stream out of sync. Put the runtime
        // back only after validating every row, including after an idle reload.
        let mut runtime = match self.runtime.take() {
            Some(runtime) => runtime,
            None => self.open()?,
        };

        let rows = runtime.infer(texts, task)?;
        self.last = Instant::now();
        self.runtime = Some(runtime);

        Ok(rows)
    }

    fn open(&self) -> io::Result<Runtime> {
        let runtime = Runtime::open(&self.config)?;

        if runtime.dimension() != self.dim {
            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok(runtime)
    }

    #[cfg(test)]
    pub(super) fn expire(&mut self) {
        self.idle = Duration::from_secs(1);
        self.last -= Duration::from_secs(2);
    }
}
