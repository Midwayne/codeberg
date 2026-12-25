//! Embedding: model runtimes, the document cache, and their coordination.

mod cache;
mod config;
mod deadline;
mod embedder;
#[cfg(feature = "onnx")]
mod onnx;
mod priority;
mod process;
mod recent;
mod runtime;
mod worker;

#[cfg(test)]
mod tests;

pub use cache::Cache;
pub use config::WorkerConfig;
pub use embedder::Embedder;
use sha2::{Digest, Sha256};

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

/// The cache key of a chunk body.
pub(crate) fn document_key(text: &str) -> DocumentKey {
    Sha256::digest(text.as_bytes()).into()
}
