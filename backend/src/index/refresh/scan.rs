//! One scan: reuse unchanged sources, restore saved parses, parse the rest.

use super::{ignored, max_file_bytes, owner};
use crate::index::parsing::{Input, Parsers};
use crate::index::{snapshot::Saved, watch::Changes, Index, Source};
use crate::workspace::{self, Repo, Walk};
use sha2::{Digest, Sha256};
use std::fs::Metadata;
use std::io;
use std::path::Path;
use std::sync::Arc;

pub(super) struct Scan<'a> {
    previous: &'a Index,
    changes: &'a Changes,
    pub next: Index,
    saved: Saved,
    parsers: Parsers,
    graph: bool,
    max_bytes: u64,
    pub parsed_any: bool,
}

impl<'a> Scan<'a> {
    pub(super) fn new(
        previous: &'a Index,
        changes: &'a Changes,
        saved: Saved,
        graph: bool,
    ) -> Self {
        let next = Index {
            stopped: previous.stopped.clone(),
            progress: previous.progress.clone(),
            next_id: previous.next_id.max(saved.next_id),
            neighbors: previous.neighbors.clone(),
            worker: previous.worker.clone(),
            ..Index::default()
        };

        Self {
            previous,
            changes,
            next,
            saved,
            parsers: Parsers::default(),
            graph,
            max_bytes: max_file_bytes(),
            parsed_any: false,
        }
    }

    pub(super) fn walk_all(&mut self, repos: &[Repo]) -> io::Result<()> {
        for repo in repos {
            self.walk(repo, &repo.root, repos)?;
        }

        Ok(())
    }

    /// Re-read only the changed paths. Removed files and directories drop out.
    pub(super) fn walk_changed(&mut self, repos: &[Repo]) -> io::Result<()> {
        self.next.files = self.previous.files.clone();

        for path in self.changes.paths() {
            let Some((repo, _)) = owner(repos, path).filter(|_| !ignored(repos, path)) else {
                continue;
            };

            let stale: Vec<_> = self
                .next
                .files
                .range(path.to_path_buf()..)
                .take_while(|(file, _)| file.starts_with(path))
                .map(|(file, _)| file.clone())
                .collect();
            for file in stale {
                self.next.files.remove(&file);
            }

            match std::fs::symlink_metadata(path) {
                Ok(metadata) if metadata.is_dir() => self.walk(repo, path, repos)?,
                Ok(metadata) => self.add(repo, path, &metadata)?,
                Err(_) => {}
            }
        }

        Ok(())
    }

    fn walk(&mut self, repo: &Repo, dir: &Path, repos: &[Repo]) -> io::Result<()> {
        self.next.progress.begin(&repo.key, "counting", 0);

        for entry in workspace::walk(dir, repos, Walk::Index).flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };

            if metadata.is_file() {
                self.next.progress.advance(1);
                self.add(repo, entry.path(), &metadata)?;
            }
        }

        Ok(())
    }

    fn add(&mut self, repo: &Repo, path: &Path, metadata: &Metadata) -> io::Result<()> {
        if let Some(source) = self.source(repo, path, metadata)? {
            self.next.files.insert(path.to_path_buf(), source);
        }

        Ok(())
    }

    fn eligible<'p>(&self, path: &'p Path, metadata: &Metadata) -> Option<Input<'p>> {
        let input = Input::for_path(path)?;
        let too_large = self.max_bytes > 0 && metadata.len() > self.max_bytes;

        (metadata.is_file() && !too_large).then_some(input)
    }

    fn source(
        &mut self,
        repo: &Repo,
        path: &Path,
        metadata: &Metadata,
    ) -> io::Result<Option<Arc<Source>>> {
        let Some(input) = self.eligible(path, metadata) else {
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

        let Ok(bytes) = std::fs::read(path) else {
            return Ok(None);
        };
        if workspace::binary(&bytes) {
            return Ok(None);
        }

        let digest = Sha256::digest(&bytes).into();
        let data = workspace::decode(bytes);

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
        self.next.assign_ids(&mut parsed);

        Ok(Some(Arc::new(Source {
            imports: parsed.imports,
            file: parsed.file,
            modules: parsed.modules,
            chunks: parsed.chunks,
            stamp,
            digest,
            size,
        })))
    }
}
