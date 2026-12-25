use super::Graph;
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

fn language(path: &Path) -> &str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
    {
        "rs" => "rust",
        "py" => "python",
        "rb" => "ruby",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" => "javascript",
        "kt" => "kotlin",
        other => other,
    }
}

impl Graph<'_> {
    fn languages(&self) -> Vec<Value> {
        let mut counts = BTreeMap::new();
        let mut files = HashSet::new();

        for node in &self.nodes {
            if files.insert((&node.repo, &node.path)) {
                *counts.entry(language(&node.path)).or_insert(0usize) += 1;
            }
        }

        let mut languages: Vec<_> = counts.into_iter().collect();
        languages.sort_by_key(|&(_, count)| Reverse(count));

        languages
            .into_iter()
            .map(|(lang, files)| json!({ "lang": lang, "files": files }))
            .collect()
    }

    fn call_degrees(&self) -> HashMap<u64, usize> {
        let mut degrees = HashMap::new();

        for edge in self.edges.iter().filter(|edge| edge.kind == "calls") {
            for id in [edge.src.id, edge.dst.id] {
                *degrees.entry(id).or_default() += 1;
            }
        }

        degrees
    }

    pub(super) fn architecture(&self, args: &Value, repo: &str) -> Value {
        let degrees = self.call_degrees();
        let mut hubs = Vec::new();
        let mut entrypoints = Vec::new();

        for node in self.nodes.iter().filter(|node| node.kind != "file") {
            if matches!(
                node.symbol.as_str(),
                "main" | "Main" | "ServeHTTP" | "Handler"
            ) {
                entrypoints.push(Symbol::new(node, 0));
            }

            if let Some(&degree) = degrees.get(&node.id) {
                hubs.push(Symbol::new(node, degree));
            }
        }

        hubs.sort_by_key(|hub| Reverse(hub.degree));
        hubs.truncate(number(args, "hub_limit", 10));

        let refs = self
            .edges
            .iter()
            .filter(|edge| edge.kind != "defines")
            .count();

        json!({
            "repo": repo,
            "nodes": self.nodes.len(),
            "refs": refs,
            "languages": self.languages(),
            "hubs": hubs,
            "entrypoints": entrypoints,
        })
    }
}
