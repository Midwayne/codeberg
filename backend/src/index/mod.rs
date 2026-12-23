//! Shared index snapshot. Refresh builds its replacement before publication.
mod export;
mod graph;
mod parsing;
mod refresh;
mod search;
mod symbols;
mod vectors;
mod watch;

pub(crate) use watch::LiveIndex;

use crate::{embeddings::Worker, workspace::Repo};
pub use export::export_chunks;
use serde::Serialize;
use std::{path::PathBuf, sync::Arc};

#[derive(Default, Clone)]
pub struct Index {
    pub stopped: Arc<std::sync::Mutex<bool>>,
    files: std::collections::BTreeMap<PathBuf, Arc<Source>>,
    next_id: u64,
    neighbors: Option<Arc<vectors::Neighbors>>,
    pub worker: Option<Arc<std::sync::Mutex<Worker>>>,
}

#[derive(Clone)]
struct Source {
    stamp: std::time::SystemTime,
    digest: [u8; 32],
    size: u64,
    imports: graph::imports::Imports,
    file: Option<Chunk>,
    chunks: Vec<Chunk>,
}

#[derive(Serialize, Clone)]
struct Chunk {
    id: u64,
    repo: String,
    path: PathBuf,
    symbol: String,
    kind: &'static str,
    start_line: usize,
    end_line: usize,
    #[serde(skip)]
    body: String,
    #[serde(skip)]
    vector: Arc<[f32]>,
    #[serde(skip)]
    calls: Vec<(String, usize, Option<String>)>,
    #[serde(skip)]
    scope: graph::resolve::Scope,
    #[serde(skip)]
    uses: Vec<graph::uses::Usage>,
    #[serde(skip)]
    parent: Option<usize>,
    #[serde(skip)]
    occurrence: usize,
}

pub(crate) fn backend_name() -> &'static str {
    vectors::remote::backend()
}

pub(super) fn clear_remote(repos: &[Repo]) -> std::io::Result<()> {
    vectors::remote::clear(repos)
}

pub(super) fn graph_enabled() -> bool {
    !matches!(
        std::env::var("CBERG_GRAPH")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "0" | "off" | "false" | "no"
    )
}
