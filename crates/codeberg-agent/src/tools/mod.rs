//! Native agent tools, shared execution contracts, and backend interfaces.

pub mod browser;
pub mod canvas;
pub mod codebase;
pub mod codebase_trait;
pub mod core;
pub mod mcp_bridge;
pub mod script;
pub mod web;

pub use codebase_trait::{CodeSearchBackend, CodeSearchCatalog, CodeSearchError, CodeSearchResult};
pub use core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
