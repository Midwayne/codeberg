//! Build the next snapshot from live sources, a saved index, and fresh parses.

use super::parsing::{Input, Parsers};
use super::{graph_enabled, snapshot::Saved, watch::Changes, Index, Source};
use crate::workspace::{self, Repo};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;
use std::sync::Arc;

struct Scan<'a> {
    previous: &'a Index,
    changes: &'a Changes,
    next: Index,
    saved: Saved,
    parsers: Parsers,
    graph: bool,
    max_bytes: u64,
    parsed_any: bool,
}

impl Index {
    pub fn refresh(&self, repos: &[Repo]) -> io::Result<Self> {
        self.refresh_changed(repos, &Changes::default(), None, false)
    }

    pub(super) fn refresh_changed(
        &self,
        repos: &[Repo],
        changes: &Changes,
        cache: Option<&Path>,
        first: bool,
    ) -> io::Result<Self> {
        let graph = graph_enabled();
        let saved = cache
            .filter(|_| first)
            .and_then(|path| Saved::load(path, repos, graph))
            .unwrap_or_default();
        let previous_count = self.files.len() + saved.files.len();
        let mut scan = Scan::new(self, changes, saved, graph)?;

        for repo in repos {
            for entry in workspace::walk(&repo.root, repos, None).flatten() {
                if let Some(source) = scan.source(repo, &entry)? {
                    scan.next.files.insert(entry.into_path(), source);
                }
            }
        }

        let mut next = scan.next;
        self.publish_vectors(&mut next, repos)?;

        let changed = scan.parsed_any || previous_count != next.files.len();
        if let Some(path) = cache.filter(|_| changed) {
            if let Err(error) = next.save_parsed(path, repos, graph) {
                eprintln!("Could not save parsed index: {error}");
            }
        }

        Ok(next)
    }
}

impl<'a> Scan<'a> {
    fn new(
        previous: &'a Index,
        changes: &'a Changes,
        saved: Saved,
        graph: bool,
    ) -> io::Result<Self> {
        let max_bytes = std::env::var("CBERG_MAX_FILE_BYTES")
            .ok()
            .filter(|value| !value.is_empty())
            .map_or(Ok(1_048_576), |value| value.parse())
            .map_err(io::Error::other)?;

        let next = Index {
            stopped: previous.stopped.clone(),
            next_id: previous.next_id.max(saved.next_id),
            worker: previous.worker.clone(),
            ..Index::default()
        };

        Ok(Self {
            previous,
            changes,
            next,
            saved,
            parsers: Parsers::default(),
            graph,
            max_bytes,
            parsed_any: false,
        })
    }

    fn eligible<'p>(&self, entry: &'p ignore::DirEntry) -> Option<(Input<'p>, std::fs::Metadata)> {
        let input = Input::for_path(entry.path())?;
        let metadata = entry.metadata().ok()?;

        if !metadata.is_file() || (self.max_bytes > 0 && metadata.len() > self.max_bytes) {
            return None;
        }

        Some((input, metadata))
    }

    fn source(&mut self, repo: &Repo, entry: &ignore::DirEntry) -> io::Result<Option<Arc<Source>>> {
        let path = entry.path();
        let Some((input, metadata)) = self.eligible(entry) else {
            return Ok(None);
        };

        let stamp = metadata.modified()?;
        let size = metadata.len();

        let old = self
            .previous
            .files
            .get(path)
            .filter(|source| source.stamp == stamp);
        if let Some(source) =
            old.filter(|source| source.size == size && !self.changes.includes(path))
        {
            return Ok(Some(source.clone()));
        }

        let Ok(data) = std::fs::read_to_string(path) else {
            return Ok(None);
        };
        let digest = Sha256::digest(data.as_bytes()).into();

        // Watcher events can identify edits with unchanged size and timestamp.
        if let Some(source) = old.filter(|source| source.digest == digest) {
            return Ok(Some(source.clone()));
        }

        if let Some(mut source) = self.saved.restore(path, digest, &data) {
            source.stamp = stamp;
            return Ok(Some(Arc::new(source)));
        }

        let relative = path.strip_prefix(&repo.root).map_err(io::Error::other)?;
        let Some(mut parsed) = self
            .parsers
            .parse(repo, relative, input, &data, self.graph)?
        else {
            return Ok(None);
        };

        self.parsed_any = true;
        self.next.assign_ids_and_vectors(&mut parsed)?;

        Ok(Some(Arc::new(Source {
            imports: parsed.imports,
            file: parsed.file,
            chunks: parsed.chunks,
            stamp,
            digest,
            size,
        })))
    }
}
