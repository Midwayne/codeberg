//! Native agent tools, shared execution contracts, and backend interfaces.

pub mod canvas;
pub mod codebase_trait;
pub mod core;
pub mod web;

pub use codebase_trait::{CodeSearchBackend, CodeSearchCatalog, CodeSearchError, CodeSearchResult};
pub use core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
