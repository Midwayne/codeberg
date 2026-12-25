use super::providers::{canonical, destinations, Targets};
use super::Import;
use crate::index::graph::calls::Occurrence;
use crate::index::graph::{Edge, Graph};
use crate::index::{Chunk, Index, Source};
use crate::workspace::Repo;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

fn relative_target<'a>(
    index: &'a Index,
    path: &Path,
    module: &str,
    lang: &str,
) -> Option<&'a Source> {
    let candidate = canonical(&path.parent()?.join(module));

    if let Some(source) = index.files.get(&candidate) {
        return Some(source);
    }

    if lang == "js" && candidate.extension().is_some_and(|ext| ext == "js") {
        if let Some(source) = index.files.get(&candidate.with_extension("ts")) {
            return Some(source);
        }
    }

    let suffixes: &[&str] = match lang {
        "js" => &[".ts", ".js", ".tsx", "/index.ts", "/index.js"],
        "rb" => &[".rb"],
        _ => &[],
    };

    suffixes.iter().find_map(|suffix| {
        let mut path = candidate.as_os_str().to_owned();
        path.push(suffix);

        index.files.get(Path::new(&path)).map(AsRef::as_ref)
    })
}

impl Import {
    fn targets<'a>(
        &self,
        index: &'a Index,
        providers: &Targets<'a>,
        path: &Path,
        lang: &str,
    ) -> Vec<&'a Source> {
        if self.module.starts_with('.') || matches!(lang, "c" | "h" | "rb") {
            return relative_target(index, path, &self.module, lang)
                .into_iter()
                .collect();
        }

        providers
            .get(&(lang, self.module.clone()))
            .cloned()
            .unwrap_or_default()
    }

    fn symbol<'a>(&'a self, usage: &Occurrence<'a>, lang: &str) -> Option<&'a str> {
        match self.namespace.as_deref() {
            Some(namespace) if usage.receiver != Some(namespace) => return None,
            None if lang == "js" && usage.receiver.is_some() => return None,
            _ => {}
        }

        if self.aliases.is_empty() {
            Some(usage.name)
        } else {
            self.aliases.get(usage.name).map(String::as_str)
        }
    }
}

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

    fn record(&mut self, import: &Import, lang: &str, caller: &'a Chunk, target: &'a Source) {
        let references = caller
            .other_uses()
            .filter(|usage| usage.kind == "references");

        for usage in caller.call_sites().chain(references) {
            let Some(symbol) = import.symbol(&usage, lang) else {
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

            let mut candidates = target.chunks.iter().filter(|node| node.symbol == symbol);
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
    pub(in crate::index::graph) fn link_imports(&mut self, index: &'a Index, repos: &[Repo]) {
        let providers = destinations(index, repos);
        let mut bindings = Bindings::new(&self.edges);
        let mut imports = HashSet::new();

        for (path, source) in &index.files {
            let Some(file) = &source.file else { continue };
            let lang = match file.path.extension().and_then(|ext| ext.to_str()) {
                Some("ts" | "tsx" | "jsx" | "mjs") => "js",
                Some(ext) => ext,
                None => continue,
            };

            for import in &source.imports.entries {
                for target in import.targets(index, &providers, path, lang) {
                    let Some(dst) = &target.file else { continue };

                    if !imports.insert((file.id, dst.id, import.line)) {
                        continue;
                    }

                    self.edges
                        .push(Edge::new("imports", file, dst, import.line));

                    for caller in &source.chunks {
                        bindings.record(import, lang, caller, target);
                    }
                }
            }
        }

        bindings.apply(&mut self.edges);
    }
}
