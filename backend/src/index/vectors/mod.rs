//! Vector search backends. Local USearch is the default.

mod local;
mod pgvector;
mod qdrant;
pub(super) mod remote;

use crate::api::{Error, Result};
use crate::index::{Chunk, Index, Source};
use crate::workspace::Repo;
use std::collections::HashMap;
use std::io;
use std::sync::Arc;

pub(super) const MAX_HITS: usize = 64;

pub(super) struct Neighbors {
    engine: Engine,
    // Locations refer only to immutable sources in this snapshot.
    locations: HashMap<u64, (Arc<Source>, usize)>,
}

enum Engine {
    Local(usearch::Index),
    Remote(Box<remote::Remote>),
}

impl Neighbors {
    pub(super) fn build(
        snapshot: &Index,
        repos: &[Repo],
        dimensions: usize,
    ) -> io::Result<Option<Arc<Self>>> {
        let mut locations = HashMap::new();

        for source in snapshot.files.values() {
            for (position, chunk) in source.chunks.iter().enumerate() {
                locations.insert(chunk.id, (source.clone(), position));
            }
        }

        // An empty remote snapshot must still retire the previous generation.
        let engine = match remote::Remote::publish(snapshot, dimensions, repos)? {
            Some(remote) => Engine::Remote(Box::new(remote)),
            None if locations.is_empty() => return Ok(None),
            None => Engine::Local(local::build(snapshot, dimensions, locations.len())?),
        };

        Ok(Some(Arc::new(Self { engine, locations })))
    }

    fn chunk(&self, id: u64) -> Option<&Chunk> {
        let (source, position) = self.locations.get(&id)?;
        source.chunks.get(*position)
    }

    pub(super) fn search(
        &self,
        vector: &[f32],
        filter: impl Fn(&Chunk) -> bool,
    ) -> Result<Vec<(f32, &Chunk)>> {
        let allowed = |id| self.chunk(id).is_some_and(&filter);

        match &self.engine {
            Engine::Local(engine) => {
                let found = engine
                    .filtered_search(vector, MAX_HITS, allowed)
                    .map_err(|_| Error(500, "IO_ERROR"))?;

                Ok(found
                    .keys
                    .into_iter()
                    .zip(found.distances)
                    .filter_map(|(id, distance)| Some((1.0 - distance, self.chunk(id)?)))
                    .collect())
            }
            Engine::Remote(remote) => {
                let ids: Vec<_> = self
                    .locations
                    .keys()
                    .copied()
                    .filter(|&id| allowed(id))
                    .collect();
                let hits = remote.nearest(vector, &ids)?;

                Ok(hits
                    .into_iter()
                    .filter_map(|(id, score)| {
                        let chunk = self.chunk(id).filter(|chunk| filter(chunk))?;

                        Some((score, chunk))
                    })
                    .collect())
            }
        }
    }
}
