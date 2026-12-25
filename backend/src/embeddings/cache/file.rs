//! The cache file: a model header, then fixed-size records of a body
//! digest, its vector as half-precision floats, and an xxh3 checksum.
//!
//! Records are only ever appended; a rewrite goes to a new file that
//! replaces the old one by rename. A mapping of the old file therefore stays
//! valid, and a damaged record costs only its own vector.

use super::super::DocumentKey;
use half::f16;
use memmap2::Mmap;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::Path;
use xxhash_rust::xxh3::xxh3_64;

const KEY: usize = 32;
const CHECKSUM: usize = 8;
pub(super) const HEADER: usize = 32;

/// Identifies the model and dimension a file's vectors belong to.
pub(super) fn header(model: &str, dim: usize) -> [u8; HEADER] {
    Sha256::digest(format!("codeberg-2\0{model}\0{dim}")).into()
}

pub(super) fn record_size(dim: usize) -> usize {
    KEY + 2 * dim + CHECKSUM
}

/// Half-precision bytes for one vector.
pub(super) fn encode(values: &[f32]) -> Box<[u8]> {
    values
        .iter()
        .flat_map(|value| f16::from_f32(*value).to_le_bytes())
        .collect()
}

pub(super) fn decode(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f16::from_le_bytes(*pair).to_f32())
        .collect()
}

/// The stored records of a cache file, mapped read-only.
pub(super) struct Stored {
    map: Option<Mmap>,
    dim: usize,
}

impl Stored {
    pub(super) fn empty(dim: usize) -> Self {
        Self { map: None, dim }
    }

    /// Map `path` if it starts with `header`. `None` for a foreign or
    /// missing file.
    pub(super) fn open(path: &Path, header: &[u8; HEADER], dim: usize) -> io::Result<Self> {
        let file = File::open(path)?;

        // SAFETY: Codeberg never truncates or rewrites a cache file in place;
        // it only appends, or replaces the file by rename, so the mapped
        // bytes stay valid for the life of the mapping.
        let map = unsafe { Mmap::map(&file)? };

        if map.get(..HEADER) != Some(header.as_slice()) {
            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok(Self {
            map: Some(map),
            dim,
        })
    }

    /// Whole records after the header. A partial tail is ignored.
    pub(super) fn len(&self) -> usize {
        let bytes = self.map.as_ref().map_or(0, |map| map.len() - HEADER);

        bytes / record_size(self.dim)
    }

    /// Appending is safe only to this model's file, ending on a record
    /// boundary. A missing or foreign file must be rewritten instead.
    pub(super) fn appendable(&self) -> bool {
        self.map
            .as_ref()
            .is_some_and(|map| (map.len() - HEADER).is_multiple_of(record_size(self.dim)))
    }

    fn record(&self, index: usize) -> &[u8] {
        let size = record_size(self.dim);
        let start = HEADER + index * size;

        &self
            .map
            .as_ref()
            .expect("a stored record implies a mapping")[start..start + size]
    }

    /// The key of a record whose checksum matches, else `None`.
    pub(super) fn verified_key(&self, index: usize) -> Option<DocumentKey> {
        let record = self.record(index);
        let (body, checksum) = record.split_at(record.len() - CHECKSUM);

        if xxh3_64(body).to_le_bytes() != checksum {
            return None;
        }

        body[..KEY].try_into().ok()
    }

    pub(super) fn values(&self, index: usize) -> &[u8] {
        let record = self.record(index);

        &record[KEY..record.len() - CHECKSUM]
    }
}

/// Write one record: key, half-precision values, checksum.
pub(super) fn write_record(
    out: &mut impl Write,
    key: &DocumentKey,
    values: &[u8],
) -> io::Result<()> {
    let mut body = Vec::with_capacity(KEY + values.len());
    body.extend_from_slice(key);
    body.extend_from_slice(values);

    out.write_all(&body)?;
    out.write_all(&xxh3_64(&body).to_le_bytes())
}

/// Append records to an existing file and flush them to disk.
pub(super) fn append<'a>(
    path: &Path,
    records: impl Iterator<Item = (&'a DocumentKey, &'a [u8])>,
) -> io::Result<()> {
    let file = OpenOptions::new().append(true).open(path)?;
    let mut out = BufWriter::new(&file);

    for (key, values) in records {
        write_record(&mut out, key, values)?;
    }

    out.flush()?;
    drop(out);
    file.sync_all()
}

/// Write a complete file next to `path`, then move it into place.
pub(super) fn rewrite<'a>(
    path: &Path,
    header: &[u8; HEADER],
    records: impl Iterator<Item = (&'a DocumentKey, &'a [u8])>,
) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;

    let temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut out = BufWriter::new(&temp);
    out.write_all(header)?;

    for (key, values) in records {
        write_record(&mut out, key, values)?;
    }

    out.flush()?;
    drop(out);
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;

    Ok(())
}
