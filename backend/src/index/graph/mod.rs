//! Graph construction and query dispatch over an index snapshot.

mod architecture;
mod calls;
mod changes;
pub(super) mod imports;
mod references;
pub(super) mod resolve;
mod resolver;
mod trace;
pub(super) mod uses;

#[cfg(test)]
mod quality_tests;

pub(super) use calls::call;

use crate::api::{string, Result};
use crate::index::{Chunk, Index, Source};
use crate::workspace::{self, Repo};
use serde_json::{json, Value};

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
            _ if self.src.path == self.dst.path => 0.9,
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

struct Graph<'a> {
    nodes: Vec<&'a Chunk>,
    edges: Vec<Edge<'a>>,
}

impl Index {
    pub fn graph(&self, name: &str, args: &Value, repos: &[Repo]) -> Result<Value> {
        let repo = string(args, "repo");
        if !repo.is_empty() {
            workspace::select(repos, repo)?;
        }

        // Architecture is scoped before resolution. Other queries can cross roots.
        let scope = if name == "get_architecture" { repo } else { "" };
        let graph = Graph::build(self, repos, scope);

        match name {
            "get_architecture" => {
                let label = match (repo, repos) {
                    ("", [only]) => &only.key,
                    _ => repo,
                };

                Ok(graph.architecture(args, label))
            }
            "detect_changes" => graph.changes(args, repos),
            "trace_path" => graph.trace(args),
            _ => graph.references(args, repos, None),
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

        Graph::new(Vec::new()).references(args, repos, Some(graph_error))
    }
}

impl<'a> Graph<'a> {
    /// Nodes and edges for `scope` ("" for every root), with imports linked.
    fn build(index: &'a Index, repos: &[Repo], scope: &str) -> Self {
        let nodes = index
            .files
            .values()
            .flat_map(|source| source.chunks.iter().chain(&source.file))
            .filter(|node| node.is_graph_node())
            .filter(|node| scope.is_empty() || node.repo == scope)
            .collect();

        let mut graph = Self::new(nodes);

        for source in index.files.values() {
            if let Some(file) = &source.file {
                if scope.is_empty() || file.repo == scope {
                    graph.add_definitions(file, source);
                }
            }
        }

        graph.link_imports(index, repos, scope);
        graph
    }

    fn new(nodes: Vec<&'a Chunk>) -> Self {
        let resolver = resolver::Resolver::new(&nodes);
        let mut edges = Vec::new();

        for &node in &nodes {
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
        }

        Self { nodes, edges }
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
