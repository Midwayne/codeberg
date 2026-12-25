//! Link import edges and let unique imported definitions replace name-based
//! call edges.

use super::providers::Providers;
use super::targets::language;
use super::Import;
use crate::index::graph::{Edge, Graph};
use crate::index::{Chunk, Index, Source};
use crate::workspace::Repo;
use std::collections::{BTreeMap, HashSet};

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Site<'a> {
    caller: u64,
    line: usize,
    name: &'a str,
    kind: &'static str,
}

impl<'a> Site<'a> {
    fn from_edge(edge: &Edge<'a>) -> Self {
        Self {
            caller: edge.src.id,
            line: edge.line,
            name: &edge.dst.symbol,
            kind: edge.kind,
        }
    }
}

struct Bindings<'a> {
    local: HashSet<Site<'a>>,
    // None marks an ambiguous site. Only unique imports replace inferred edges.
    resolved: BTreeMap<Site<'a>, Option<Edge<'a>>>,
}

impl<'a> Bindings<'a> {
    fn new(edges: &[Edge<'a>]) -> Self {
        let local = edges
            .iter()
            .filter(|edge| edge.src.repo == edge.dst.repo && edge.src.path == edge.dst.path)
            .map(Site::from_edge)
            .collect();

        Self {
            local,
            resolved: BTreeMap::new(),
        }
    }

    fn record(
        &mut self,
        import: &Import,
        lang: &str,
        caller: &'a Chunk,
        target: (&'a Source, bool),
    ) {
        let (source, whole) = target;
        let references = caller
            .other_uses()
            .filter(|usage| usage.kind == "references");

        for usage in caller.call_sites().chain(references) {
            let Some(symbol) = import.symbol(&usage, lang, whole) else {
                continue;
            };

            let site = Site {
                caller: caller.id,
                line: usage.line,
                name: usage.name,
                kind: usage.kind,
            };

            let binding = usage.receiver.unwrap_or(usage.name);
            if caller.scope.shadowed(binding) || self.local.contains(&site) {
                continue;
            }

            let mut candidates = source.chunks.iter().filter(|node| node.symbol == symbol);
            let Some(dst) = candidates.next() else {
                continue;
            };

            let unique = candidates
                .next()
                .is_none()
                .then(|| Edge::new(usage.kind, caller, dst, usage.line));
            self.resolved
                .entry(site)
                .and_modify(|edge| *edge = None)
                .or_insert(unique);
        }
    }

    fn apply(self, edges: &mut Vec<Edge<'a>>) {
        edges.retain(|edge| !matches!(self.resolved.get(&Site::from_edge(edge)), Some(Some(_))));
        edges.extend(self.resolved.into_values().flatten());
    }
}

impl<'a> Graph<'a> {
    /// Link imports from files in `scope` ("" for every root). An import that
    /// names no file links to a module node, one per repository and module.
    pub(in crate::index::graph) fn link_imports(
        &mut self,
        index: &'a Index,
        repos: &[Repo],
        scope: &str,
    ) {
        let providers = Providers::new(index, repos);
        let mut bindings = Bindings::new(&self.edges);
        let mut linked = HashSet::new();
        let mut modules: BTreeMap<(&str, &str), &'a Chunk> = BTreeMap::new();

        for (path, source) in &index.files {
            let Some(file) = source
                .file
                .as_ref()
                .filter(|f| scope.is_empty() || f.repo == scope)
            else {
                continue;
            };
            let Some(lang) = language(&file.path) else {
                continue;
            };
            let Some(repo) = repos.iter().find(|repo| repo.key == file.repo) else {
                continue;
            };

            for import in &source.imports.entries {
                let targets = import.targets(index, &providers, path, repo, lang);

                if targets.is_empty() {
                    let module = source.modules.iter().find(|m| m.symbol == import.module);
                    if let Some(module) = module {
                        let node = *modules
                            .entry((&file.repo, &module.symbol))
                            .or_insert(module);
                        self.edges
                            .push(Edge::new("imports", file, node, import.line));
                    }
                }

                for target in targets {
                    let Some(dst) = &target.0.file else { continue };

                    if linked.insert((file.id, dst.id, import.line)) {
                        self.edges
                            .push(Edge::new("imports", file, dst, import.line));
                    }

                    for caller in &source.chunks {
                        bindings.record(import, lang, caller, target);
                    }
                }
            }
        }

        self.nodes.extend(modules.into_values());
        bindings.apply(&mut self.edges);
    }
}
