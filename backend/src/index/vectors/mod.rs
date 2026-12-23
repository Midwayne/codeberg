//! Vector search backends. Local USearch is the default.
mod pgvector;
mod qdrant;
pub(super) mod remote;
use crate::api::{Error, Result};
use crate::index::{Chunk, Index, Source};
use crate::workspace::Repo;
use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use usearch::{IndexOptions, MetricKind, ScalarKind};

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
            for (i, c) in source.chunks.iter().enumerate() {
                locations.insert(c.id, (source.clone(), i));
            }
        }
        if let Some(remote) = remote::Remote::publish(snapshot, dimensions, repos)? {
            return Ok(Some(Arc::new(Self {
                engine: Engine::Remote(Box::new(remote)),
                locations,
            })));
        }
        if locations.is_empty() {
            return Ok(None);
        }
        let quantization = match std::env::var("CBERG_INDEX_QUANT").as_deref() {
            Ok("f32") => ScalarKind::F32,
            Ok("i8" | "") | Err(_) => ScalarKind::I8,
            _ => return Err(io::Error::other("invalid CBERG_INDEX_QUANT")),
        };
        let options = IndexOptions {
            dimensions,
            metric: MetricKind::Cos,
            quantization,
            connectivity: 16,
            expansion_add: 128,
            expansion_search: 64,
            multi: false,
        };
        let mut engine = usearch::new_index(&options).map_err(io::Error::other)?;
        if quantization == ScalarKind::I8 {
            // USearch 2.25.3 treats orthogonal i8 vectors as an exact match.
            // Mirror the norm checks in the legacy provider.
            engine.change_metric::<i8>(Box::new(move |a, b| {
                // SAFETY: This callback is attached only to this fixed-width i8 index.
                // USearch supplies two vectors valid for the duration of the call.
                let (x, y) = unsafe {
                    (
                        std::slice::from_raw_parts(a, dimensions),
                        std::slice::from_raw_parts(b, dimensions),
                    )
                };
                cosine_distance(x, y)
            }));
        }
        engine.reserve(locations.len()).map_err(io::Error::other)?;
        for chunk in snapshot.files.values().flat_map(|f| &f.chunks) {
            if chunk.vector.len() != dimensions {
                return Err(io::ErrorKind::InvalidData.into());
            }
            engine
                .add(chunk.id, chunk.vector.as_ref())
                .map_err(io::Error::other)?;
        }
        Ok(Some(Arc::new(Self {
            engine: Engine::Local(engine),
            locations,
        })))
    }

    pub(super) fn search(
        &self,
        vector: &[f32],
        filter: impl Fn(&Chunk) -> bool,
    ) -> Result<Vec<(f32, &Chunk)>> {
        let chunk = |id: &u64| {
            let (source, i) = self.locations.get(id)?;
            source.chunks.get(*i)
        };
        let engine = match &self.engine {
            Engine::Local(engine) => engine,
            Engine::Remote(remote) => {
                let allowed: Vec<_> = self
                    .locations
                    .keys()
                    .filter(|id| chunk(id).is_some_and(&filter))
                    .copied()
                    .collect();
                let hits = remote.nearest(vector, &allowed)?;
                return Ok(hits
                    .into_iter()
                    .filter_map(|(id, score)| chunk(&id).filter(|c| filter(c)).map(|c| (score, c)))
                    .collect());
            }
        };
        let found = engine
            .filtered_search(vector, 64, |id| chunk(&id).is_some_and(&filter))
            .map_err(|_| Error(500, "IO_ERROR"))?;
        Ok(found
            .keys
            .iter()
            .zip(found.distances)
            .filter_map(|(id, distance)| Some((1.0 - distance, chunk(id)?)))
            .collect())
    }
}

fn cosine_distance(x: &[i8], y: &[i8]) -> f32 {
    let (mut dot, mut xx, mut yy) = (0i64, 0i64, 0i64);
    for (&a, &b) in x.iter().zip(y) {
        let (a, b) = (i64::from(a), i64::from(b));
        dot += a * b;
        xx += a * a;
        yy += b * b;
    }
    match (xx, yy) {
        (0, 0) => 0.0,
        (0, _) | (_, 0) => 1.0,
        _ => 1.0 - dot as f32 / (xx as f32 * yy as f32).sqrt(),
    }
}
