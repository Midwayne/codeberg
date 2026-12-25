//! Dispatch inference and validate complete batches before the worker can reuse them.

#[cfg(feature = "onnx")]
use super::onnx;
use super::{process::Process, WorkerConfig};
use std::io;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Task {
    Query,
    Document,
}

pub(super) enum Runtime {
    Process(Process),
    #[cfg(feature = "onnx")]
    Onnx(Box<onnx::Model>, usize),
}

impl Runtime {
    pub(super) fn open(config: &WorkerConfig) -> io::Result<Self> {
        #[cfg(feature = "onnx")]
        if config.backend == "onnx" {
            let mut model = std::panic::catch_unwind(|| onnx::Model::load(&config.model))
                .map_err(|_| {
                    io::Error::other("cannot load ONNX Runtime, check ORT_DYLIB_PATH")
                })??;
            let dim = model
                .batch(&["code"])?
                .first()
                .ok_or(io::ErrorKind::InvalidData)?
                .len();

            return Ok(Self::Onnx(Box::new(model), dim));
        }

        Process::start(config).map(Self::Process)
    }

    pub(super) fn dimension(&self) -> usize {
        match self {
            Self::Process(process) => process.dim,
            #[cfg(feature = "onnx")]
            Self::Onnx(_, dim) => *dim,
        }
    }

    pub(super) fn infer(&mut self, texts: &[&str], task: Task) -> io::Result<Vec<Vec<f32>>> {
        let mut rows = match self {
            Self::Process(process) => process.batch(texts, task),
            #[cfg(feature = "onnx")]
            Self::Onnx(model, _) => model.batch(texts),
        }?;

        if rows.len() != texts.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }

        for row in &mut rows {
            normalize(row, self.dimension())?;
        }

        Ok(rows)
    }
}

fn normalize(row: &mut [f32], dimension: usize) -> io::Result<()> {
    if row.len() != dimension {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let norm = row.iter().map(|value| value * value).sum::<f32>().sqrt();
    if !norm.is_finite() || norm == 0.0 {
        return Err(io::ErrorKind::InvalidData.into());
    }

    for value in row {
        *value /= norm;
    }

    Ok(())
}
