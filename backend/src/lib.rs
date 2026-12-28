//! Codeberg's HTTP backend and indexer. See each module for its entry points.

mod api;
mod embeddings;
mod index;
mod model_catalog;
mod projects;
#[cfg(unix)]
mod session_files;
mod session_metadata;
#[cfg(unix)]
pub mod session_page;
mod settings;
#[cfg(unix)]
pub mod sidebar;
mod sync;
mod workspace;

pub use api::{app, monitor, with_worker};
pub use embeddings::{onnx_available, shutdown_workers, WorkerConfig};
pub use index::export_chunks;
pub use model_catalog::ModelCatalog;
pub use projects::{catalog, startup, startup_with_registry, ProjectRegistry};
pub use session_metadata::session_metadata;
