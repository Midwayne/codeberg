use super::{Edge, Graph};
use crate::api::number;
use crate::index::Chunk;
use serde::Serialize;
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

#[derive(Serialize)]
struct Symbol<'a> {
    repo: &'a str,
    name: &'a str,
    path: &'a Path,
    kind: &'static str,
    degree: usize,
}

impl<'a> Symbol<'a> {
    fn new(node: &'a Chunk, degree: usize) -> Self {
        Self {
            repo: &node.repo,
            name: &node.symbol,
            path: &node.path,
            kind: node.kind,
            degree,
        }
    }
}

const ENTRYPOINTS: [&str; 4] = ["main", "Main", "ServeHTTP", "Handler"];
const PER_ENTRYPOINT: usize = 8;
const MAX_HUBS: usize = 64;

/// Code languages only; documents and configuration are not counted.
fn language(path: &Path) -> Option<&'static str> {
    crate::index::parsing::language_name(path.extension()?.to_str()?)
}

impl Graph {
    /// Nodes in `scope` ("" for every root).
    fn nodes_in<'a>(&'a self, scope: &'a str) -> impl Iterator<Item = &'a Chunk> {
        self.nodes()
            .filter(move |node| scope.is_empty() || *node.repo == *scope)
    }

    /// Edges that start in `scope`, as resolving only that root would find.
    fn edges_in<'a>(&'a self, scope: &'a str) -> impl Iterator<Item = Edge<'a>> {
        self.edges()
            .filter(move |edge| scope.is_empty() || *edge.src.repo == *scope)
    }

    fn languages(&self, scope: &str) -> Vec<Value> {
        let mut counts = BTreeMap::new();
        let mut files = HashSet::new();

        for node in self.nodes_in(scope).filter(|node| node.kind == "file") {
            if let Some(lang) =
                language(&node.path).filter(|_| files.insert((&node.repo, &node.path)))
            {
                *counts.entry(lang).or_insert(0usize) += 1;
            }
        }

        let mut languages: Vec<_> = counts.into_iter().collect();
        languages.sort_by_key(|&(_, count)| Reverse(count));

        languages
            .into_iter()
            .map(|(lang, files)| json!({ "lang": lang, "files": files }))
            .collect()
    }

    fn call_degrees(&self, scope: &str) -> HashMap<u64, usize> {
        let mut degrees = HashMap::new();

        for edge in self.edges_in(scope).filter(|edge| edge.kind == "calls") {
            for id in [edge.src.id, edge.dst.id] {
                *degrees.entry(id).or_default() += 1;
            }
        }

        degrees
    }

    /// Summarize `scope` ("" for every root), reported as `label`.
    pub(super) fn architecture(&self, args: &Value, scope: &str, label: &str) -> Value {
        let degrees = self.call_degrees(scope);
        let mut hubs = Vec::new();
        let mut entrypoints: Vec<Symbol> = Vec::new();
        let mut nodes = 0;

        for node in self.nodes_in(scope) {
            nodes += 1;

            if matches!(node.kind, "file" | "module") {
                continue;
            }

            let named = ENTRYPOINTS.contains(&node.symbol.as_str());
            let room =
                entrypoints.iter().filter(|e| e.name == node.symbol).count() < PER_ENTRYPOINT;
            if named && room {
                entrypoints.push(Symbol::new(node, 0));
            }

            if let Some(&degree) = degrees.get(&node.id) {
                hubs.push((node.id, Symbol::new(node, degree)));
            }
        }

        hubs.sort_by_key(|(id, hub)| (Reverse(hub.degree), *id));
        hubs.truncate(number(args, "hub_limit", 10).min(MAX_HUBS));
        let hubs: Vec<_> = hubs.into_iter().map(|(_, hub)| hub).collect();

        let refs = self
            .edges_in(scope)
            .filter(|edge| edge.kind != "defines")
            .count();

        json!({
            "repo": label,
            "nodes": nodes,
            "refs": refs,
            "languages": self.languages(scope),
            "hubs": hubs,
            "entrypoints": entrypoints,
        })
    }
}
