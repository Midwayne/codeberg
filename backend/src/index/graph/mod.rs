//! Graph construction and query dispatch over an index snapshot.

mod architecture;
mod calls;
mod changes;
pub(super) mod imports;
mod references;
pub(super) mod resolve;
mod trace;
pub(super) mod uses;

#[cfg(test)]
mod quality_tests;

pub(super) use calls::call;

use crate::api::{string, Result, MISSING};
use crate::index::{Chunk, Index, Source};
use crate::workspace::Repo;
use serde_json::{json, Value};

struct Edge<'a> {
    kind: &'static str,
    src: &'a Chunk,
    dst: &'a Chunk,
    line: usize,
}

impl<'a> Edge<'a> {
    fn new(kind: &'static str, src: &'a Chunk, dst: &'a Chunk, line: usize) -> Self {
        Self {
            kind,
            src,
            dst,
            line,
        }
    }

    fn resolution(&self) -> (&'static str, f64) {
        if self.src.repo != self.dst.repo {
            return ("import", 0.95);
        }

        let confidence = match self.kind {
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
        if !repo.is_empty() && !repos.iter().any(|root| root.key == repo) {
            return Err(MISSING);
        }

        // Architecture is scoped before resolution. Other queries can cross roots.
        if name == "get_architecture" {
            let label = match (repo, repos) {
                ("", [only]) => &only.key,
                _ => repo,
            };

            return Ok(Graph::build(self, repo).architecture(args, label));
        }

        let mut graph = Graph::build(self, "");
        graph.link_imports(self, repos);

        match name {
            "detect_changes" => graph.changes(args, repos),
            "trace_path" => graph.trace(args),
            "find_references" => graph.references(args, repos),
            _ => Err(MISSING),
        }
    }
}

impl<'a> Graph<'a> {
    fn build(index: &'a Index, repo: &str) -> Self {
        let nodes = index
            .files
            .values()
            .flat_map(|source| source.chunks.iter().chain(&source.file))
            .filter(|node| !matches!(node.kind, "section" | "window" | "key"))
            .filter(|node| repo.is_empty() || node.repo == repo)
            .collect();

        let mut graph = Self::new(nodes);

        for source in index.files.values() {
            if let Some(file) = &source.file {
                if repo.is_empty() || file.repo == repo {
                    graph.add_definitions(file, source);
                }
            }
        }

        graph
    }

    fn new(nodes: Vec<&'a Chunk>) -> Self {
        let resolver = resolve::Resolver::new(&nodes);
        let mut edges = Vec::new();

        for &node in &nodes {
            for usage in node.other_uses().chain(node.call_sites()) {
                let Some(target) = resolver.resolve(node, usage.name, usage.receiver, usage.line)
                else {
                    continue;
                };

                if node.id == target.id && usage.kind != "calls" {
                    continue;
                }

                // Out-of-body methods point back to their owner during parsing.
                let (src, dst) = match usage.kind {
                    "contains" => (target, node),
                    _ => (node, target),
                };

                edges.push(Edge::new(usage.kind, src, dst, usage.line));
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
