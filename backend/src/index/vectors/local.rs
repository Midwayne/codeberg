//! Local USearch construction and the fixed-width i8 distance callback.

use crate::index::Index;
use std::io;
use usearch::{IndexOptions, MetricKind, ScalarKind};

pub(super) fn build(
    snapshot: &Index,
    dimensions: usize,
    capacity: usize,
) -> io::Result<usearch::Index> {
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
        set_distance(&mut engine, dimensions);
    }

    engine.reserve(capacity).map_err(io::Error::other)?;

    for chunk in snapshot.chunks() {
        if chunk.vector.len() != dimensions {
            return Err(io::ErrorKind::InvalidData.into());
        }

        engine
            .add(chunk.id, chunk.vector.as_ref())
            .map_err(io::Error::other)?;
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
