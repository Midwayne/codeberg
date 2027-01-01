//! Codeberg's HTTP backend and indexer. See each module for its entry points.

mod api;
mod control_client;
mod control_input;
mod embeddings;
pub mod execution;
mod index;
pub mod local_views;
pub mod managed_search;
mod model_catalog;
pub mod platform;
mod projects;
pub mod run_manager;
pub mod run_replay;
pub mod schedules;
mod session_blobs;
mod session_files;
pub mod session_page;
mod session_queries;
pub mod session_search;
pub mod session_store;
mod settings;
pub mod settings_file;
pub mod sidebar;
mod sync;
pub mod tool_settings;
pub mod update_bridge;
pub mod usage;
mod workspace;

pub use api::{app, monitor, with_worker, InProcessBackend};
pub use control_client::Reply as ControlReply;
pub use embeddings::{onnx_available, shutdown_workers, WorkerConfig};
pub use index::export_chunks;
pub use model_catalog::ModelCatalog;
pub use projects::{
    catalog, discover_queues, startup, startup_with_registry, ProjectRegistry, QueueDiscovery,
};
pub use session_queries::{message_payloads, session_metadata};
pub use workspace::citations::read_citation;
