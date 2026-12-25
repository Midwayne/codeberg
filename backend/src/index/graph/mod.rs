//! Graph construction and query dispatch over an index snapshot.

mod architecture;
mod calls;
mod changes;
mod compact;
pub(super) mod imports;
mod references;
pub(super) mod resolve;
mod resolver;
mod trace;
pub(super) mod uses;

#[cfg(test)]
mod quality_tests;

pub(super) use calls::call;
pub(super) use compact::Graph;

use crate::api::{string, Result};
use crate::index::{Chunk, Index, Source};
use crate::workspace::{self, Repo};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

struct Edge<'a> {
    kind: &'static str,
    src: &'a Chunk,
    dst: &'a Chunk,
    line: usize,
    // Set when a name matched several definitions.
    confidence: Option<f64>,
}

impl<'a> Edge<'a> {
    fn new(kind: &'static str, src: &'a Chunk, dst: &'a Chunk, line: usize) -> Self {
        Self {
            kind,
            src,
            dst,
            line,
            confidence: None,
        }
    }

    fn resolution(&self) -> (&'static str, f64) {
        if self.src.repo != self.dst.repo {
            return ("import", 0.95);
        }

        let confidence = match self.kind {
            _ if self.confidence.is_some() => self.confidence.unwrap_or_default(),
            "contains" | "defines" | "imports" => 1.0,
            _ if self.src.same_file(self.dst) => 0.9,
            _ => 0.75,
        };

        ("textual", confidence)
    }

    fn value(&self) -> Value {
        let (resolution, confidence) = self.resolution();

        json!({
            "src_repo": self.src.repo,
            "src": self.src.id,
            "src_name": self.src.symbol,
            "src_path": self.src.path,
            "dst_repo": self.dst.repo,
            "dst": self.dst.id,
            "dst_name": self.dst.symbol,
            "dst_path": self.dst.path,
            "kind": self.kind,
            "resolution": resolution,
            "confidence": confidence,
            "line": self.line,
        })
    }
}

/// A snapshot's resolved graph, shared by clones of the same snapshot (the
/// parsed and the embedded publication). A new snapshot starts empty.
#[derive(Default, Clone)]
pub(super) struct Cache(Arc<OnceLock<Graph>>);

#[cfg(test)]
impl Cache {
    pub(super) fn is_built(&self) -> bool {
        self.0.get().is_some()
    }
}

/// Collects nodes and resolved edges before they are frozen into a [`Graph`].
struct Builder<'a> {
    nodes: Vec<&'a Chunk>,
    edges: Vec<Edge<'a>>,
}

impl Index {
    pub fn graph(&self, name: &str, args: &Value, repos: &[Repo]) -> Result<Value> {
        let repo = string(args, "repo");
        if !repo.is_empty() {
            workspace::select(repos, repo)?;
        }

        let graph = self.resolved_graph(repos);

        match name {
            "get_architecture" => {
                let label = match (repo, repos) {
                    ("", [only]) => &only.key,
                    _ => repo,
                };

                Ok(graph.architecture(args, repo, label))
            }
            "detect_changes" => graph.changes(args, repos),
            "trace_path" => graph.trace(args),
            _ => graph.references(self, args, repos, None),
        }
    }

    /// Reference lookup while the graph is unavailable: `graph_error` says
    /// why, and text matches are still returned.
    pub fn text_references(
        &self,
        args: &Value,
        repos: &[Repo],
        graph_error: String,
    ) -> Result<Value> {
        let repo = string(args, "repo");
        if !repo.is_empty() {
            workspace::select(repos, repo)?;
        }

        Graph::default().references(self, args, repos, Some(graph_error))
    }

    /// This snapshot's graph across every root, resolved on first use.
    fn resolved_graph(&self, repos: &[Repo]) -> &Graph {
        self.graph.0.get_or_init(|| {
            let builder = Builder::build(self, repos);
            let sources = self.files.values().map(Arc::clone).collect();

            Graph::freeze(builder, sources)
        })
    }
}

impl<'a> Builder<'a> {
    /// Nodes and edges for every root, with imports linked.
    fn build(index: &'a Index, repos: &[Repo]) -> Self {
        let nodes = index
            .files
            .values()
            .flat_map(|source| source.chunks.iter().chain(&source.file))
            .filter(|node| node.is_graph_node())
            .collect();

        let mut builder = Self::new(nodes);

        for source in index.files.values() {
            if let Some(file) = &source.file {
                builder.add_definitions(file, source);
            }
        }

        builder.link_imports(index, repos);
        builder
    }

    /// Resolve every node's uses on all cores. Edges keep node order, so the
    /// result matches a sequential pass.
    fn new(nodes: Vec<&'a Chunk>) -> Self {
        let resolver = resolver::Resolver::new(&nodes);

        let edges = nodes
            .par_iter()
            .flat_map_iter(|&node| Self::resolved(&resolver, node))
            .collect();

        Self { nodes, edges }
    }

    /// Edges for the uses inside `node`.
    fn resolved(resolver: &resolver::Resolver<'a>, node: &'a Chunk) -> Vec<Edge<'a>> {
        let mut edges = Vec::new();

        for usage in node.other_uses().chain(node.call_sites()) {
            let targets = resolver.resolve(node, usage.name, usage.receiver, usage.line);

            for target in targets.nodes {
                if node.id == target.id && usage.kind != "calls" {
                    continue;
                }

                // Out-of-body methods point back to their owner during parsing.
                let (src, dst) = match usage.kind {
                    "contains" => (target, node),
                    _ => (node, target),
                };

                let mut edge = Edge::new(usage.kind, src, dst, usage.line);
                edge.confidence = targets.confidence;
                edges.push(edge);
            }
        }

        edges
    }

    fn add_definitions(&mut self, file: &'a Chunk, source: &'a Source) {
        for node in source.chunks.iter().rev() {
            self.edges
                .push(Edge::new("defines", file, node, node.start_line));

            if let Some(parent) = node.parent {
                let owner = &source.chunks[parent];
                self.edges
                    .push(Edge::new("contains", owner, node, node.start_line));
            }
        }
    }
}
