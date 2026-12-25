//! Shared index snapshot. Refresh builds its replacement before publication.

mod cancel;
mod export;
mod graph;
mod lookup;
mod parsing;
mod progress;
mod publication;
mod refresh;
mod search;
mod snapshot;
mod symbols;
mod text_search;
mod threads;
mod vectors;
mod watch;

pub(crate) use watch::LiveIndex;

use crate::{embeddings::Embedder, workspace::Repo};
pub use export::export_chunks;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default, Clone)]
pub struct Index {
    stopped: Arc<cancel::Cancel>,
    progress: Arc<progress::Progress>,
    files: BTreeMap<PathBuf, Arc<Source>>,
    next_id: u64,
    neighbors: Option<Arc<vectors::Neighbors>>,
    worker: Option<Arc<Embedder>>,
    graph: graph::Cache,
    lookup: lookup::Cache,
}

#[derive(Clone, Serialize, Deserialize)]
struct Source {
    // Never trusted across restarts: an offline edit may keep both the
    // timestamp and the size, so saved parses are checked by `digest`.
    #[serde(skip, default = "epoch")]
    stamp: SystemTime,
    digest: u128,
    size: u64,
    imports: graph::imports::Imports,
    file: Option<Chunk>,
    #[serde(default)]
    modules: Vec<Chunk>,
    chunks: Vec<Chunk>,
}

fn epoch() -> SystemTime {
    UNIX_EPOCH
}

type Kind = &'static str;

/// Chunk categories search filters accept, compared case-insensitively.
const CHUNK_KINDS: [Kind; 8] = [
    "function",
    "method",
    "class",
    "struct",
    "interface",
    "window",
    "section",
    "key",
];

/// Every static label a snapshot may store: chunk, graph node and edge kinds.
const LABELS: [Kind; 14] = [
    "function",
    "method",
    "class",
    "struct",
    "interface",
    "window",
    "section",
    "key",
    "file",
    "module",
    "inherits",
    "references",
    "contains",
    "calls",
];

fn label(value: &str, labels: &[Kind]) -> Option<Kind> {
    labels
        .iter()
        .copied()
        .find(|known| known.eq_ignore_ascii_case(value))
}

/// A chunk-kind filter. Empty or unknown kinds do not filter, as before.
pub(super) fn chunk_kind(value: &str) -> Option<Kind> {
    label(value, &CHUNK_KINDS)
}

#[derive(Serialize, Deserialize, Clone)]
struct Chunk {
    id: u64,
    // Shared by every chunk of a file.
    repo: Arc<str>,
    path: Arc<Path>,
    symbol: String,
    #[serde(deserialize_with = "snapshot::kind")]
    kind: Kind,
    start_line: usize,
    end_line: usize,
    range: std::ops::Range<usize>,
    // The whole file; the body is `text[range]`. Nested chunks share it.
    #[serde(skip)]
    text: Arc<str>,
    // The embedding cache key of `body`.
    #[serde(skip)]
    key: crate::embeddings::DocumentKey,
    calls: Vec<(String, usize, Option<String>)>,
    scope: graph::resolve::Scope,
    uses: Vec<graph::uses::Usage>,
    parent: Option<usize>,
    occurrence: usize,
}

impl Chunk {
    fn body(&self) -> &str {
        self.text.get(self.range.clone()).unwrap_or_default()
    }

    /// Whether both chunks come from the same file. Chunks of one file share
    /// their path, and comparing bytes avoids `Path`'s component parsing,
    /// which dominated graph resolution on large projects.
    fn same_file(&self, other: &Chunk) -> bool {
        Arc::ptr_eq(&self.path, &other.path) || self.path.as_os_str() == other.path.as_os_str()
    }
}

impl Index {
    /// Build this snapshot's lookups now if `previous`'s were in use, so the
    /// first symbol query after an edit does not wait for them. The graph is
    /// left to its first query: rebuilding it on every save would cost
    /// seconds of CPU on large projects even when nobody asks.
    pub(super) fn prepare_like(&self, previous: &Index) {
        if previous.lookup.is_built() {
            self.lookup();
        }
    }

    fn chunks(&self) -> impl Iterator<Item = &Chunk> {
        self.files.values().flat_map(|source| &source.chunks)
    }
}

pub(crate) fn backend_name() -> &'static str {
    vectors::remote::backend()
}

/// Delete a project's remote vectors, including those the C indexer left.
pub(super) fn clear_remote(store: &std::path::Path, repos: &[Repo]) -> std::io::Result<()> {
    vectors::remote::clear(&vectors::Namespace::new(Some(store), repos))
}

pub(super) fn graph_enabled() -> bool {
    crate::settings::not_disabled("CBERG_GRAPH")
}
