//! Read the first Rust cache format (`.rust-v1`: full-precision vectors with
//! SHA-256 record checksums) once, so upgrading does not re-embed a project.

use super::super::DocumentKey;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

fn header(model: &str, dim: usize) -> [u8; 32] {
    Sha256::digest(format!("codeberg-1\0{model}\0{dim}")).into()
}

/// Every intact record of a v1 file for this model. Damaged records are
/// skipped; a foreign header yields nothing.
pub(super) fn read(
    path: &Path,
    model: &str,
    dim: usize,
) -> io::Result<Vec<(DocumentKey, Vec<f32>)>> {
    let mut input = BufReader::new(File::open(path)?);
    let mut found = [0; 32];
    input.read_exact(&mut found)?;

    if found != header(model, dim) {
        return Ok(Vec::new());
    }

    let mut record = vec![0u8; 32 + dim * 4];
    let mut checksum = [0u8; 32];
    let mut vectors = Vec::new();

    while input.read_exact(&mut record).is_ok() && input.read_exact(&mut checksum).is_ok() {
        if Sha256::digest(&record)[..] != checksum {
            continue;
        }

        let key = record[..32].try_into().expect("32-byte key");
        let values: Vec<_> = record[32..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect();

        if values.iter().all(|value| value.is_finite()) {
            vectors.push((key, values));
        }
    }

    Ok(vectors)
}
