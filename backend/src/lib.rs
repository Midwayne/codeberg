//! Codeberg's HTTP backend and indexer. See each module for its entry points.

mod api;
mod control_client;
mod control_input;
mod embeddings;
pub mod execution;
mod index;
#[cfg(unix)]
pub mod local_views;
pub mod managed_search;
mod model_catalog;
mod projects;
#[cfg(unix)]
pub mod run_manager;
#[cfg(unix)]
pub mod run_replay;
pub mod schedules;
#[cfg(unix)]
mod session_blobs;
#[cfg(unix)]
mod session_files;
#[cfg(unix)]
pub mod session_page;
mod session_queries;
pub mod session_search;
pub mod session_store;
mod settings;
#[cfg(unix)]
pub mod settings_file;
#[cfg(unix)]
pub mod sidebar;
mod sync;
pub mod tool_settings;
pub mod update_bridge;
#[cfg(unix)]
pub mod usage;
mod workspace;

pub use api::{app, monitor, with_worker, InProcessBackend};
pub use control_client::Reply as ControlReply;
pub use embeddings::{onnx_available, shutdown_workers, WorkerConfig};
pub use index::export_chunks;
pub use model_catalog::ModelCatalog;
pub use projects::{catalog, startup, startup_with_registry, ProjectRegistry};
#[cfg(unix)]
pub use projects::{discover_queues, QueueDiscovery};
pub use session_queries::{message_payloads, session_metadata};
pub use workspace::citations::read_citation;
