//! One scan: reuse unchanged sources, restore saved parses, parse the rest.
//!
//! Candidates are collected in path order, visited in parallel with one set
//! of parsers per thread, and committed in path order, so chunk IDs do not
//! depend on thread timing.

use super::{ignored, max_file_bytes, owner};
use crate::index::parsing::{Input, Parsed, Parsers};
use crate::index::{snapshot, snapshot::Saved, watch::Changes, Index, Source};
use crate::workspace::{self, Repo, Walk};
use rayon::prelude::*;
use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub(super) struct Scan<'a> {
    previous: &'a Index,
    changes: &'a Changes,
    pub next: Index,
    saved: Saved,
    graph: bool,
    max_bytes: u64,
    pub parsed_any: bool,
}

/// A file to visit, with its previous parse from the saved snapshot.
struct Candidate<'r> {
    repo: &'r Repo,
    path: PathBuf,
    stamp: SystemTime,
    size: u64,
    saved: Option<Source>,
}

enum Outcome {
    Reused(Arc<Source>),
    Restored(Source),
    Parsed(Parsed, Fingerprint),
    Skipped,
}

/// What identifies the file contents a parse came from.
struct Fingerprint {
    stamp: SystemTime,
    size: u64,
    digest: u128,
}

fn digest(bytes: &[u8]) -> u128 {
    xxhash_rust::xxh3::xxh3_128(bytes)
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
            graph,
            max_bytes: max_file_bytes(),
            parsed_any: false,
        }
    }

    pub(super) fn walk_all(&mut self, repos: &'a [Repo]) -> io::Result<()> {
        let mut candidates = Vec::new();

        for repo in repos {
            self.collect(repo, &repo.root, repos, &mut candidates);
        }

        self.visit(candidates)
    }

    /// Re-read only the changed paths. Removed files and directories drop out.
    pub(super) fn walk_changed(&mut self, repos: &'a [Repo]) -> io::Result<()> {
        self.next.files = self.previous.files.clone();
        let mut candidates = Vec::new();

        for path in self.changes.paths() {
            let Some((repo, _)) = owner(repos, path).filter(|_| !ignored(repos, path)) else {
                continue;
            };

            self.forget(path);

            match std::fs::symlink_metadata(path) {
                Ok(metadata) if metadata.is_dir() => {
                    self.collect(repo, path, repos, &mut candidates)
                }
                Ok(metadata) => candidates.extend(self.candidate(repo, path, &metadata)),
                Err(_) => {}
            }
        }

        // A directory and a file inside it may both have changed.
        candidates.sort_by(|left, right| left.path.cmp(&right.path));
        candidates.dedup_by(|left, right| left.path == right.path);

        self.visit(candidates)
    }

    /// Drop `path` and everything below it from the next snapshot.
    fn forget(&mut self, path: &Path) {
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
    }

    fn collect(
        &mut self,
        repo: &'a Repo,
        dir: &Path,
        repos: &[Repo],
        candidates: &mut Vec<Candidate<'a>>,
    ) {
        self.next.progress.begin(&repo.key, "counting", 0);

        for entry in workspace::walk(dir, repos, Walk::Index).flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };

            if metadata.is_file() {
                self.next.progress.advance(1);
                candidates.extend(self.candidate(repo, entry.path(), &metadata));
            }
        }
    }

    /// An indexable file, or `None` for other files and oversized ones.
    fn candidate(
        &mut self,
        repo: &'a Repo,
        path: &Path,
        metadata: &Metadata,
    ) -> Option<Candidate<'a>> {
        Input::for_path(path)?;

        let too_large = self.max_bytes > 0 && metadata.len() > self.max_bytes;
        if !metadata.is_file() || too_large {
            return None;
        }

        Some(Candidate {
            repo,
            path: path.to_path_buf(),
            stamp: metadata.modified().ok()?,
            size: metadata.len(),
            saved: self.saved.files.remove(path),
        })
    }

    /// Visit every candidate in parallel, then commit in candidate order.
    fn visit(&mut self, candidates: Vec<Candidate<'_>>) -> io::Result<()> {
        let outcomes: Vec<_> = candidates
            .into_par_iter()
            .map_init(Parsers::default, |parsers, candidate| {
                let path = candidate.path.clone();
                (path, self.outcome(parsers, candidate))
            })
            .collect();

        for (path, outcome) in outcomes {
            let source = match outcome? {
                Outcome::Reused(source) => source,
                Outcome::Restored(source) => Arc::new(source),
                Outcome::Parsed(parsed, fingerprint) => self.commit(parsed, fingerprint),
                Outcome::Skipped => continue,
            };

            self.next.files.insert(path, source);
        }

        Ok(())
    }

    fn commit(&mut self, mut parsed: Parsed, fingerprint: Fingerprint) -> Arc<Source> {
        self.parsed_any = true;
        self.next.assign_ids(&mut parsed);

        Arc::new(Source {
            imports: parsed.imports,
            file: parsed.file,
            modules: parsed.modules,
            chunks: parsed.chunks,
            stamp: fingerprint.stamp,
            digest: fingerprint.digest,
            size: fingerprint.size,
        })
    }

    fn outcome(&self, parsers: &mut Parsers, candidate: Candidate<'_>) -> io::Result<Outcome> {
        let Candidate {
            repo,
            path,
            stamp,
            size,
            saved,
        } = candidate;

        // An unchanged timestamp and size is trusted unless the watcher saw an edit.
        let trusted = |source: &Source| {
            source.stamp == stamp && source.size == size && !self.changes.includes(&path)
        };

        let old = self.previous.files.get(&path);
        if let Some(source) = old.filter(|source| trusted(source)) {
            return Ok(Outcome::Reused(source.clone()));
        }

        let Ok(bytes) = std::fs::read(&path) else {
            return Ok(Outcome::Skipped);
        };
        if workspace::binary(&bytes) {
            return Ok(Outcome::Skipped);
        }

        let digest = digest(&bytes);
        let data: Arc<str> = workspace::decode(bytes).into();

        // Watcher events can identify edits with unchanged size and timestamp.
        if let Some(source) = old.filter(|source| source.digest == digest) {
            return Ok(Outcome::Reused(source.clone()));
        }

        let saved = saved.filter(|source| source.digest == digest);
        if let Some(mut source) = saved.and_then(|source| snapshot::restore(source, &data)) {
            source.stamp = stamp;
            return Ok(Outcome::Restored(source));
        }

        let relative = path.strip_prefix(&repo.root).map_err(io::Error::other)?;
        let input = Input::for_path(&path).ok_or(io::ErrorKind::InvalidInput)?;
        let parsed = parsers.parse(repo, relative, input, &data, self.graph)?;

        Ok(match parsed {
            Some(parsed) => Outcome::Parsed(
                parsed,
                Fingerprint {
                    stamp,
                    size,
                    digest,
                },
            ),
            None => Outcome::Skipped,
        })
    }
}
