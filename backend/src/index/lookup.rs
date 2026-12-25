//! Lookups by chunk ID, file and symbol, built once per snapshot on first use.

use super::{Chunk, Index, Source};
use std::collections::{BTreeMap, HashMap};
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// A chunk, or with `position: None` a file node, in `Lookup::sources`.
#[derive(Clone, Copy)]
struct Entry {
    source: u32,
    position: Option<u32>,
}

#[derive(Default)]
pub(super) struct Lookup {
    sources: Vec<Arc<Source>>,
    ids: HashMap<u64, Entry>,
    // Sources by repository-relative path; several roots may share one.
    paths: HashMap<PathBuf, Vec<u32>>,
    // Chunks and file nodes by lowercase symbol, each list in snapshot order.
    symbols: BTreeMap<String, Vec<Entry>>,
}

/// A snapshot's lookups, shared by clones of the same snapshot (the parsed
/// and the embedded publication). A new snapshot starts empty.
#[derive(Default, Clone)]
pub(super) struct Cache(Arc<OnceLock<Lookup>>);

impl Cache {
    pub(super) fn is_built(&self) -> bool {
        self.0.get().is_some()
    }
}

impl Index {
    pub(super) fn lookup(&self) -> &Lookup {
        self.lookup.0.get_or_init(|| Lookup::new(self))
    }
}

impl Lookup {
    fn new(index: &Index) -> Self {
        let mut lookup = Self::default();

        for source in index.files.values() {
            lookup.add(source);
        }

        lookup
    }

    fn add(&mut self, source: &Arc<Source>) {
        let index = self.sources.len() as u32;
        self.sources.push(source.clone());

        if let Some(file) = &source.file {
            let entry = Entry {
                source: index,
                position: None,
            };
            self.symbol(file, entry);
        }

        for (position, chunk) in source.chunks.iter().enumerate() {
            let entry = Entry {
                source: index,
                position: Some(position as u32),
            };

            self.ids.insert(chunk.id, entry);
            self.symbol(chunk, entry);
        }

        if let Some(first) = source.chunks.first().or(source.file.as_ref()) {
            self.paths
                .entry(first.path.to_path_buf())
                .or_default()
                .push(index);
        }
    }

    fn symbol(&mut self, chunk: &Chunk, entry: Entry) {
        self.symbols
            .entry(chunk.symbol.to_ascii_lowercase())
            .or_default()
            .push(entry);
    }

    fn get(&self, entry: Entry) -> &Chunk {
        let source = &self.sources[entry.source as usize];

        match entry.position {
            Some(position) => &source.chunks[position as usize],
            None => source
                .file
                .as_ref()
                .expect("file entries have a file chunk"),
        }
    }

    pub(super) fn chunk(&self, id: u64) -> Option<&Chunk> {
        self.ids.get(&id).map(|&entry| self.get(entry))
    }

    /// Chunks of every source at this repository-relative path.
    pub(super) fn outline(&self, path: &Path) -> impl Iterator<Item = &Chunk> {
        self.paths
            .get(path)
            .into_iter()
            .flatten()
            .flat_map(|&source| &self.sources[source as usize].chunks)
    }

    /// Chunks and file nodes whose symbol is exactly `name`.
    pub(super) fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Chunk> {
        self.symbols
            .get(&name.to_ascii_lowercase())
            .into_iter()
            .flatten()
            .map(|&entry| self.get(entry))
            .filter(move |chunk| chunk.symbol == name)
    }

    /// Chunks whose lowercase symbol contains `needle` (already lowercase),
    /// exact matches first, then prefixes, then other substrings.
    pub(super) fn matching<'a>(&'a self, needle: &'a str) -> impl Iterator<Item = &'a Chunk> {
        let exact = self.symbols.get(needle).into_iter();
        let prefix = self
            .symbols
            .range::<str, _>((Bound::Excluded(needle), Bound::Unbounded))
            .take_while(move |(symbol, _)| symbol.starts_with(needle))
            .map(|(_, entries)| entries);
        let substring = self
            .symbols
            .iter()
            .filter(move |(symbol, _)| !symbol.starts_with(needle) && symbol.contains(needle))
            .map(|(_, entries)| entries);

        exact
            .chain(prefix)
            .chain(substring)
            .filter(move |_| !needle.is_empty())
            .flatten()
            .filter(|entry| entry.position.is_some())
            .map(|&entry| self.get(entry))
    }
}

#[cfg(test)]
mod tests {
    use crate::index::Index;
    use crate::workspace::Repo;
    use serde_json::json;

    #[test]
    fn find_symbol_ranks_exact_then_prefix_matches_before_other_substrings() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let many: String = (0..30).map(|n| format!("fn rerun_{n}() {{}}\n")).collect();
        std::fs::write(root.join("a.rs"), many).unwrap();
        std::fs::write(root.join("b.rs"), "fn run_all() {}\nfn run() {}").unwrap();
        let repos = [Repo {
            key: "app".into(),
            root,
        }];

        let index = Index::default().refresh(&repos).unwrap();
        let hits = index
            .query("find_symbol", &json!({"name": "RUN", "limit": 3}))
            .unwrap();
        let symbols: Vec<_> = hits
            .as_array()
            .unwrap()
            .iter()
            .map(|hit| &hit["symbol"])
            .collect();

        assert_eq!(symbols, ["run", "run_all", "rerun_0"]);
    }

    #[test]
    fn a_snapshot_prepares_the_lookups_its_predecessor_used() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join("a.rs"), "fn a() {}").unwrap();
        let repos = [Repo {
            key: "app".into(),
            root,
        }];

        let unused = Index::default().refresh(&repos).unwrap();
        let next = unused.refresh(&repos).unwrap();
        next.prepare_like(&unused, &repos);
        assert!(!next.lookup.is_built());

        next.lookup();
        let after = next.refresh(&repos).unwrap();
        after.prepare_like(&next, &repos);
        assert!(after.lookup.is_built());
        assert!(!after.graph.is_built());
    }
}
