//! Vector search backends. Local USearch is the default. Successive snapshots
//! share one engine and publish only the chunks that changed between them.

mod local;
mod pgvector;
mod qdrant;
pub(super) mod remote;

use crate::api::{Error, Result};
use crate::embeddings::Cache;
use crate::index::{cancel::Cancel, Chunk, Index, Source};
use crate::sync::lock;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

pub(super) use remote::Namespace;

pub(super) const MAX_HITS: usize = 64;

// Remote filtered searches first try this many unfiltered neighbors.
const REMOTE_OVERSAMPLE: usize = 512;

pub(super) struct Query<'a> {
    pub vector: &'a [f32],
    pub k: usize,
    pub filtered: bool,
}

impl Query<'_> {
    /// Candidate list size: wider for more results and for filters.
    fn width(&self) -> usize {
        if self.filtered {
            (8 * self.k).max(128)
        } else {
            (4 * self.k).max(64)
        }
    }
}

enum Engine {
    Local(Mutex<local::Local>),
    Remote(remote::Remote),
}

pub(super) struct Neighbors {
    engine: Arc<Engine>,
    dimensions: usize,
    // Locations refer only to immutable sources in this snapshot.
    locations: HashMap<u64, (Arc<Source>, usize)>,
}

type Rows<'a> = Vec<&'a Chunk>;

/// The cached embedding of a chunk's body. Every published chunk was
/// embedded first, so a miss means the cache and snapshot disagree.
pub(super) fn vector_of(cache: &Cache, chunk: &Chunk) -> io::Result<Vec<f32>> {
    cache
        .vector(&chunk.key)
        .ok_or(io::ErrorKind::InvalidData.into())
}

fn locations(snapshot: &Index) -> HashMap<u64, (Arc<Source>, usize)> {
    let mut locations = HashMap::new();

    for source in snapshot.files.values() {
        for (position, chunk) in source.chunks.iter().enumerate() {
            locations.insert(chunk.id, (source.clone(), position));
        }
    }

    locations
}

impl Neighbors {
    /// Publish `snapshot`, reusing `previous`'s engine when only some chunks changed.
    pub(super) fn publish(
        previous: Option<&Self>,
        snapshot: &Index,
        namespace: &Namespace,
        dimensions: usize,
        cache: &Cache,
    ) -> io::Result<Option<Arc<Self>>> {
        let locations = locations(snapshot);
        let previous = previous.filter(|p| p.dimensions == dimensions);

        let engine = match previous {
            Some(previous) => previous.updated(&locations, cache, &snapshot.stopped)?,
            None => Self::create(snapshot, namespace, dimensions, cache)?,
        };
        snapshot.stopped.check()?;

        Ok(engine.map(|engine| {
            Arc::new(Self {
                engine,
                dimensions,
                locations,
            })
        }))
    }

    // An empty remote snapshot must still retire the previous generation.
    fn create(
        snapshot: &Index,
        namespace: &Namespace,
        dims: usize,
        cache: &Cache,
    ) -> io::Result<Option<Arc<Engine>>> {
        let rows: Rows = snapshot.chunks().collect();
        let permit = snapshot.stopped.permit()?;

        let engine = match remote::Remote::open(namespace, dims)? {
            Some(remote) => {
                remote.replace(&rows, cache)?;
                Engine::Remote(remote)
            }
            None if rows.is_empty() => return Ok(None),
            None => {
                // A local build writes nothing outside this process.
                drop(permit);
                let local = local::Local::build(&rows, dims, cache, &snapshot.stopped)?;
                Engine::Local(Mutex::new(local))
            }
        };

        Ok(Some(Arc::new(engine)))
    }

    fn updated(
        &self,
        next: &HashMap<u64, (Arc<Source>, usize)>,
        cache: &Cache,
        cancel: &Cancel,
    ) -> io::Result<Option<Arc<Engine>>> {
        let removed: Vec<u64> = self
            .locations
            .keys()
            .filter(|id| !next.contains_key(id))
            .copied()
            .collect();
        let added: Rows = next
            .iter()
            .filter(|(id, _)| !self.locations.contains_key(id))
            .filter_map(|(_, (source, position))| source.chunks.get(*position))
            .collect();

        if added.is_empty() && removed.is_empty() {
            return Ok(Some(self.engine.clone()));
        }

        let applied = match self.engine.as_ref() {
            Engine::Remote(remote) => {
                let _permit = cancel.permit()?;
                remote.update(&added, &removed, cache).map(|()| true)?
            }
            Engine::Local(local) => lock(local).update(&added, &removed, cache)?,
        };

        if applied {
            return Ok(Some(self.engine.clone()));
        }

        // A local graph with many removals is rebuilt from the next snapshot.
        let rows: Rows = next
            .values()
            .filter_map(|(source, position)| source.chunks.get(*position))
            .collect();

        let local = local::Local::build(&rows, self.dimensions, cache, cancel)?;
        Ok(Some(Arc::new(Engine::Local(Mutex::new(local)))))
    }

    #[cfg(test)]
    pub(super) fn shares_engine(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.engine, &other.engine)
    }

    fn chunk(&self, id: u64) -> Option<&Chunk> {
        let (source, position) = self.locations.get(&id)?;
        source.chunks.get(*position)
    }

    pub(super) fn search(
        &self,
        query: &Query,
        filter: impl Fn(&Chunk) -> bool,
    ) -> Result<Vec<(f32, &Chunk)>> {
        let allowed = |id| self.chunk(id).is_some_and(&filter);

        let found = match self.engine.as_ref() {
            Engine::Local(local) => {
                lock(local).search(query.vector, MAX_HITS, query.width(), allowed)
            }
            Engine::Remote(remote) => self.remote_search(remote, query, &allowed),
        }
        .map_err(|error| {
            Error::new(500, "IO_ERROR", "vector search failed")
                .with(format!("vector search failed: {error}"))
        })?;

        Ok(found
            .into_iter()
            .filter_map(|(id, score)| Some((score, self.chunk(id).filter(|c| filter(c))?)))
            .take(MAX_HITS)
            .collect())
    }

    /// Avoid sending every chunk ID: unfiltered searches need none, and most
    /// filtered searches find enough matches among oversampled neighbors.
    fn remote_search(
        &self,
        remote: &remote::Remote,
        query: &Query,
        allowed: &impl Fn(u64) -> bool,
    ) -> io::Result<Vec<(u64, f32)>> {
        if !query.filtered {
            return remote.nearest(query.vector, MAX_HITS, None);
        }

        let wide = remote.nearest(query.vector, REMOTE_OVERSAMPLE, None)?;
        let exhaustive = wide.len() < REMOTE_OVERSAMPLE;
        let kept: Vec<_> = wide.into_iter().filter(|(id, _)| allowed(*id)).collect();

        if exhaustive || kept.len() >= query.k.min(MAX_HITS) {
            return Ok(kept);
        }

        let ids: Vec<_> = self
            .locations
            .keys()
            .copied()
            .filter(|&id| allowed(id))
            .collect();
        remote.nearest(query.vector, MAX_HITS, Some(&ids))
    }
}
