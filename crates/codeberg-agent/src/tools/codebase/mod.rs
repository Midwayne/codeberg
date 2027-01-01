//! In-process codebase tools backed by any `CodeSearchBackend`.

pub mod batch;
pub mod batch_lookup;
pub mod catalog;
mod hit_types;
pub mod hits;
pub mod lexical;
pub mod repo_map;
pub mod search_bundle;
mod search_bundle_output;
mod search_bundle_plan;
pub mod search_code;
mod search_code_expand;
pub mod spill;
pub mod timeout;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

pub use batch::{is_batchable, BatchTool, BATCH_TOOL, MAX_BATCH_TOOL_CALLS};
pub use batch_lookup::{BatchLookupTool, MAX_BATCH_CALLS};
pub use catalog::{build_catalog_tools, BackendToolExecutor, ToolResultSink};
pub use hits::SearchHit;
pub use repo_map::RepoMapTool;
pub use search_bundle::SearchBundleTool;
pub use search_code::{SearchCodeTool, SearchHitSink, SearchMode};
pub use timeout::{parse_timeout_ms, tool_timeout_from_env, DEFAULT_TOOL_TIMEOUT};

use crate::tools::codebase_trait::{CodeSearchBackend, CodeSearchCatalog, CodeSearchError};
use crate::tools::core::{ToolExecutor, ToolRegistry};

/// Default result count used by `search_code` when the caller omits `k`.
pub const DEFAULT_SEARCH_K: usize = 8;

/// Options controlling codebase tool assembly.
#[derive(Clone)]
pub struct CodebaseToolOptions {
    pub default_search_k: usize,
    pub timeout: Option<Duration>,
    pub include_search_bundle: bool,
    pub on_search_results: Option<SearchHitSink>,
    pub on_tool_result: Option<ToolResultSink>,
}

impl Default for CodebaseToolOptions {
    fn default() -> Self {
        Self {
            default_search_k: DEFAULT_SEARCH_K,
            timeout: Some(DEFAULT_TOOL_TIMEOUT),
            include_search_bundle: true,
            on_search_results: None,
            on_tool_result: None,
        }
    }
}

/// Discovers the backend catalog and returns all codebase `ToolExecutor`s.
pub async fn build_codebase_tools(
    backend: Arc<dyn CodeSearchBackend>,
    opts: CodebaseToolOptions,
) -> Result<Vec<Arc<dyn ToolExecutor>>, CodeSearchError> {
    let catalog = backend.list_tools().await?;

    Ok(build_codebase_tools_from_catalog(backend, &catalog, opts))
}

/// Builds all codebase `ToolExecutor`s from an already-fetched `CodeSearchCatalog`.
pub fn build_codebase_tools_from_catalog(
    backend: Arc<dyn CodeSearchBackend>,
    catalog: &CodeSearchCatalog,
    opts: CodebaseToolOptions,
) -> Vec<Arc<dyn ToolExecutor>> {
    let names: HashSet<&str> = catalog
        .tools
        .iter()
        .map(|spec| spec.name.as_str())
        .collect();
    let has_hybrid = names.contains("hybrid_search");
    let has_dense = names.contains("search");
    let has_find_symbol = names.contains("find_symbol");
    let has_get_chunk = names.contains("get_chunk");
    let has_tree = names.contains("tree");
    let has_architecture = names.contains("get_architecture");

    let mode = if has_hybrid {
        SearchMode::Hybrid
    } else if has_dense {
        SearchMode::Dense
    } else {
        SearchMode::Lexical
    };

    let mut executors = build_catalog_tools(
        Arc::clone(&backend),
        &catalog.tools,
        &catalog.spill_names,
        opts.timeout,
        opts.on_tool_result,
    );

    executors.push(Arc::new(SearchCodeTool::new(
        Arc::clone(&backend),
        mode,
        has_find_symbol,
        has_get_chunk,
        opts.default_search_k,
        opts.timeout,
        opts.on_search_results.clone(),
    )));

    executors.push(Arc::new(BatchLookupTool::new(
        Arc::clone(&backend),
        catalog.batch_names.clone(),
        opts.timeout,
    )));

    if names.contains("repos") {
        executors.push(Arc::new(RepoMapTool::new(
            Arc::clone(&backend),
            has_tree,
            has_architecture,
            opts.timeout,
        )));
    }

    if opts.include_search_bundle {
        executors.push(Arc::new(
            SearchBundleTool::new(
                backend,
                has_hybrid,
                has_find_symbol,
                has_get_chunk,
                opts.timeout,
                opts.on_search_results,
            )
            .with_mode(mode),
        ));
    }

    executors
}

/// Discovers the backend catalog and returns a populated deterministic `ToolRegistry`.
pub async fn build_codebase_registry(
    backend: Arc<dyn CodeSearchBackend>,
    opts: CodebaseToolOptions,
) -> Result<ToolRegistry, CodeSearchError> {
    let tools = build_codebase_tools(backend, opts).await?;
    let mut registry = ToolRegistry::new();

    for tool in tools {
        registry.register(tool);
    }

    Ok(registry)
}
