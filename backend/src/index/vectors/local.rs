//! Local USearch index: parallel builds, incremental updates, per-query
//! width and the fixed-width i8 distance callback.

use super::vector_of;
use crate::embeddings::Cache;
use crate::index::{cancel::Cancel, Chunk};
use rayon::prelude::*;
use std::io;
use usearch::{IndexOptions, MetricKind, ScalarKind};

// Below this many rows parallel inserts cost more than they save.
const PARALLEL_ROWS: usize = 256;

pub(super) struct Local {
    engine: usearch::Index,
    dimensions: usize,
    live: usize,
    retired: usize,
}

impl Local {
    /// Insert `rows` from every indexing thread; USearch's graph accepts
    /// concurrent inserts once it has reserved a context per thread.
    pub(super) fn build(
        rows: &[&Chunk],
        dimensions: usize,
        cache: &Cache,
        cancel: &Cancel,
    ) -> io::Result<Self> {
        let mut local = Self {
            engine: new_engine(dimensions)?,
            dimensions,
            live: 0,
            retired: 0,
        };

        local.reserve(rows.len())?;
        local.insert_all(rows, cache, Some(cancel))?;

        local.live = rows.len();
        Ok(local)
    }

    /// Insert rows, in parallel when there are enough of them. Searches wait
    /// on the engine lock meanwhile, so this keeps that wait short.
    fn insert_all(
        &self,
        rows: &[&Chunk],
        cache: &Cache,
        cancel: Option<&Cancel>,
    ) -> io::Result<()> {
        let insert = |row: &&Chunk| {
            cancel.map_or(Ok(()), Cancel::check)?;
            self.insert(row, cache)
        };

        if rows.len() < PARALLEL_ROWS {
            rows.iter().try_for_each(insert)
        } else {
            rows.par_iter().try_for_each(insert)
        }
    }

    /// Too many removals degrade the graph; the caller then rebuilds.
    pub(super) fn update(
        &mut self,
        added: &[&Chunk],
        removed: &[u64],
        cache: &Cache,
    ) -> io::Result<bool> {
        if self.retired + removed.len() > self.live.max(1024) {
            return Ok(false);
        }

        for &id in removed {
            self.engine.remove(id).map_err(io::Error::other)?;
        }

        self.live -= removed.len().min(self.live);
        self.retired += removed.len();

        self.reserve(added.len())?;
        self.insert_all(added, cache, None)?;

        self.live += added.len();
        Ok(true)
    }

    /// Room for `extra` more rows, with a thread context for every thread
    /// that may insert them.
    fn reserve(&self, extra: usize) -> io::Result<()> {
        let needed = self.engine.size() + extra;
        let threads = rayon::current_num_threads();

        let target = if needed > self.engine.capacity() {
            needed.max(self.engine.capacity() * 2)
        } else {
            self.engine.capacity()
        };

        self.engine
            .reserve_capacity_and_threads(target, threads)
            .map_err(io::Error::other)
    }

    fn insert(&self, row: &Chunk, cache: &Cache) -> io::Result<()> {
        let vector = vector_of(cache, row)?;

        if vector.len() != self.dimensions {
            return Err(io::ErrorKind::InvalidData.into());
        }

        self.engine.add(row.id, &vector).map_err(io::Error::other)
    }

    /// Search `count` neighbors with a candidate list of `width`.
    pub(super) fn search(
        &self,
        vector: &[f32],
        count: usize,
        width: usize,
        allowed: impl Fn(u64) -> bool,
    ) -> io::Result<Vec<(u64, f32)>> {
        self.engine.change_expansion_search(width);

        let found = self
            .engine
            .filtered_search(vector, count, allowed)
            .map_err(io::Error::other)?;

        Ok(found
            .keys
            .into_iter()
            .zip(found.distances)
            .map(|(id, distance)| (id, 1.0 - distance))
            .collect())
    }
}

fn new_engine(dimensions: usize) -> io::Result<usearch::Index> {
    let quantization = match crate::settings::word("CBERG_INDEX_QUANT").as_str() {
        "f32" => ScalarKind::F32,
        "i8" | "int8" | "" => ScalarKind::I8,
        other => {
            eprintln!("Ignoring invalid CBERG_INDEX_QUANT={other:?}; using i8");
            ScalarKind::I8
        }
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
        set_distance(&mut engine, dimensions);
    }

    Ok(engine)
}

fn set_distance(engine: &mut usearch::Index, dimensions: usize) {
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

/// Sums fit in `i32`: at most 16,384 dimensions of 128² each, so the loop
/// vectorizes without widening to 64 bits.
fn cosine_distance(x: &[i8], y: &[i8]) -> f32 {
    let (mut dot, mut xx, mut yy) = (0i32, 0i32, 0i32);

    for (&a, &b) in x.iter().zip(y) {
        let (a, b) = (i32::from(a), i32::from(b));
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

#[cfg(test)]
mod tests {
    use super::cosine_distance;

    #[test]
    fn i8_cosine_handles_extreme_and_orthogonal_vectors() {
        let extreme = vec![-128i8; 16_384];
        assert!(cosine_distance(&extreme, &extreme).abs() < 1e-6);

        assert_eq!(cosine_distance(&[1, 0], &[0, 1]), 1.0);
        assert_eq!(cosine_distance(&[0, 0], &[0, 1]), 1.0);
        assert_eq!(cosine_distance(&[0, 0], &[0, 0]), 0.0);
        assert!((cosine_distance(&[3, 4], &[4, 3]) - (1.0 - 24.0 / 25.0)).abs() < 1e-6);
    }
}
