//! Incremental scans and initial vector publication.
use super::parsing::{Input, Parsed, Parsers};
use crate::embeddings::{Worker, WorkerConfig};
use crate::index::{graph_enabled, vectors, watch, Index, Source};
use crate::workspace::{self, Repo};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;

impl Index {
    pub fn refresh(&self, repos: &[Repo]) -> std::io::Result<Self> {
        self.refresh_changed(repos, &Default::default(), None, false)
    }

    pub(super) fn refresh_changed(
        &self,
        repos: &[Repo],
        changes: &watch::Changes,
        cache: Option<&std::path::Path>,
        first: bool,
    ) -> std::io::Result<Self> {
        let mut next = Self {
            stopped: self.stopped.clone(),
            next_id: self.next_id,
            worker: self.worker.clone(),
            ..Default::default()
        };
        let max_bytes = std::env::var("CBERG_MAX_FILE_BYTES")
            .ok()
            .filter(|v| !v.is_empty())
            .map_or(Ok(1_048_576), |v| v.parse::<u64>())
            .map_err(std::io::Error::other)?;
        let graph = graph_enabled();
        let mut saved = cache
            .filter(|_| first)
            .and_then(|path| super::snapshot::Saved::load(path, repos, graph))
            .unwrap_or_default();
        next.next_id = next.next_id.max(saved.next_id);
        let previous_count = self.files.len() + saved.files.len();
        let mut parsed_any = false;

        let mut parsers = Parsers::default();
        for repo in repos {
            for entry in workspace::walk(&repo.root, repos, None).flatten() {
                let path = entry.path();
                let Some(input) = Input::for_path(path) else {
                    continue;
                };
                let Ok(meta) = entry.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                let stamp = meta.modified()?;
                let size = meta.len();
                if max_bytes > 0 && size > max_bytes {
                    continue;
                }
                if let Some(old) = self
                    .files
                    .get(path)
                    .filter(|f| f.stamp == stamp && f.size == size && !changes.includes(path))
                {
                    next.files.insert(path.into(), old.clone());
                    continue;
                }
                let Ok(data) = std::fs::read_to_string(path) else {
                    continue;
                };
                // The watcher can report a real edit even when size and mtime
                // match. Reuse unchanged chunks on duplicate notifications.
                let digest: [u8; 32] = Sha256::digest(data.as_bytes()).into();
                if let Some(old) = self
                    .files
                    .get(path)
                    .filter(|f| f.digest == digest && f.stamp == stamp)
                {
                    next.files.insert(path.into(), old.clone());
                    continue;
                }
                if let Some(mut source) = saved.restore(path, digest, &data) {
                    source.stamp = stamp;
                    next.files.insert(path.into(), Arc::new(source));
                    continue;
                }

                let rel = path.strip_prefix(&repo.root).unwrap();
                let Some(mut parsed) = parsers.parse(repo, rel, input, &data, graph)? else {
                    continue;
                };
                parsed_any = true;
                next.assign_ids_and_vectors(&mut parsed)?;

                next.files.insert(
                    path.into(),
                    Arc::new(Source {
                        imports: parsed.imports,
                        file: parsed.file,
                        chunks: parsed.chunks,
                        stamp,
                        digest,
                        size,
                    }),
                );
            }
        }
        self.publish_vectors(&mut next, repos)?;

        if let Some(path) = cache.filter(|_| parsed_any || previous_count != next.files.len()) {
            if let Err(err) = next.save_parsed(path, repos, graph) {
                eprintln!("Could not save parsed index: {err}");
            }
        }

        Ok(next)
    }

    // File nodes follow their definitions in the same ID sequence.
    fn assign_ids_and_vectors(&mut self, parsed: &mut Parsed) -> std::io::Result<()> {
        let mut occurrences = HashMap::new();
        for chunk in &mut parsed.chunks {
            let count = occurrences
                .entry((chunk.kind, chunk.symbol.clone()))
                .or_insert(0);
            chunk.occurrence = *count;
            *count += 1;
            self.next_id += 1;
            chunk.id = self.next_id;
            if let Some(worker) = &self.worker {
                chunk.vector = worker.lock().unwrap().document(&chunk.body)?;
            }
        }

        if let Some(file) = &mut parsed.file {
            self.next_id += 1;
            file.id = self.next_id;
        }
        Ok(())
    }

    fn publish_vectors(&self, next: &mut Self, repos: &[Repo]) -> std::io::Result<()> {
        if let Some(worker) = &self.worker {
            let _permit = self.stopped.lock().unwrap();
            if *_permit {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let unchanged = self.next_id == next.next_id
                && self.files.len() == next.files.len()
                && self.files.iter().all(|(path, source)| {
                    next.files.get(path).is_some_and(|f| Arc::ptr_eq(f, source))
                });
            next.neighbors = if unchanged && self.neighbors.is_some() {
                self.neighbors.clone()
            } else {
                let dim = worker.lock().unwrap().dimension();
                vectors::Neighbors::build(next, repos, dim)?
            };
            worker.lock().unwrap().cache.save()?;
        }
        Ok(())
    }

    pub(super) fn embed_initial(
        mut self,
        repos: &[Repo],
        config: WorkerConfig,
    ) -> std::io::Result<Self> {
        let mut worker = Worker::start(config)?;
        worker.prefill(
            self.files
                .values()
                .flat_map(|f| f.chunks.iter().map(|c| c.body.as_str())),
            &self.stopped,
        )?;
        for source in self.files.values_mut() {
            if *self.stopped.lock().unwrap() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            for chunk in &mut Arc::make_mut(source).chunks {
                chunk.vector = worker.document(&chunk.body)?;
            }
        }
        let _permit = self.stopped.lock().unwrap();
        if *_permit {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        self.neighbors = vectors::Neighbors::build(&self, repos, worker.dimension())?;
        worker.cache.save()?;
        drop(_permit);
        self.worker = Some(Arc::new(std::sync::Mutex::new(worker)));
        Ok(self)
    }
}
