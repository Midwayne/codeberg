// Store only body digests and normalized vectors. A Rust sidecar never overwrites
// a legacy index. Model changes and corrupt records cause fresh inference.
use super::DocumentKey;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Write},
    path::PathBuf,
    sync::Arc,
};

pub struct Cache {
    path: Option<PathBuf>,
    header: [u8; 32],
    dim: usize,
    vectors: HashMap<DocumentKey, Arc<[f32]>>,
    // Keys inserted since the last write, and records the file holds.
    pending: Vec<DocumentKey>,
    stored: usize,
    // Appending is safe only to a well-formed file with this model's header.
    appendable: bool,
}

impl Cache {
    pub fn open(base: Option<PathBuf>, model: &str, dim: usize) -> Self {
        let path = base.map(|p| {
            let mut name = p.into_os_string();
            name.push(".rust-v1");
            PathBuf::from(name)
        });

        let header = Sha256::digest(format!("codeberg-1\0{model}\0{dim}")).into();
        let mut cache = Self {
            path,
            header,
            dim,
            vectors: HashMap::new(),
            pending: Vec::new(),
            stored: 0,
            appendable: false,
        };

        if cache.load().is_err() {
            cache.vectors.clear();
            cache.stored = 0;
            cache.appendable = false;
        }

        cache
    }

    fn load(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if !path.is_file() {
            return Ok(());
        }

        let file = File::open(path)?;
        let length = file.metadata()?.len();
        let mut input = BufReader::new(file);
        let mut header = [0; 32];
        input.read_exact(&mut header)?;
        if header != self.header {
            return Ok(());
        }

        let mut record = vec![0u8; 32 + self.dim * 4];
        let mut checksum = [0u8; 32];

        while input.read_exact(&mut record).is_ok() {
            input.read_exact(&mut checksum)?;
            self.stored += 1;

            if Sha256::digest(&record)[..] != checksum {
                continue;
            }

            let key = record[..32].try_into().unwrap();
            let values: Vec<_> = record[32..]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();

            if values.iter().all(|v| v.is_finite()) {
                self.vectors.insert(key, values.into());
            }
        }

        let size = (record.len() + checksum.len()) as u64;
        self.appendable = length == 32 + self.stored as u64 * size;

        Ok(())
    }

    pub fn get(&self, key: &DocumentKey) -> Option<Arc<[f32]>> {
        self.vectors.get(key).cloned()
    }

    pub fn insert(&mut self, key: DocumentKey, values: Arc<[f32]>) {
        self.pending.push(key);
        self.vectors.insert(key, values);
    }

    /// Drop vectors no snapshot references, then append new records. The file
    /// is rewritten only when stale records would outnumber live ones.
    pub fn save(&mut self) -> io::Result<()> {
        self.vectors.retain(|_, v| Arc::strong_count(v) > 1);
        self.pending.retain(|key| self.vectors.contains_key(key));

        let Some(path) = &self.path else {
            self.pending.clear();
            return Ok(());
        };
        if self.pending.is_empty() {
            return Ok(());
        }

        let garbage = self.stored + self.pending.len() > 2 * self.vectors.len();
        let compact = !self.appendable || !path.is_file() || garbage;
        if compact {
            self.rewrite()?;
        } else {
            self.append()?;
        }

        self.pending.clear();
        Ok(())
    }

    fn append(&mut self) -> io::Result<()> {
        let path = self.path.as_ref().ok_or(io::ErrorKind::NotFound)?;
        let file = OpenOptions::new().append(true).open(path)?;
        let mut out = BufWriter::new(&file);

        for key in &self.pending {
            self.write_record(&mut out, key)?;
        }

        out.flush()?;
        drop(out);
        file.sync_all()?;

        self.stored += self.pending.len();
        Ok(())
    }

    fn rewrite(&mut self) -> io::Result<()> {
        let path = self.path.as_ref().ok_or(io::ErrorKind::NotFound)?;
        let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
        std::fs::create_dir_all(parent)?;

        let temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut out = BufWriter::new(&temp);
        out.write_all(&self.header)?;

        for key in self.vectors.keys() {
            self.write_record(&mut out, key)?;
        }

        out.flush()?;
        drop(out);
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|e| e.error)?;

        self.stored = self.vectors.len();
        self.appendable = true;
        Ok(())
    }

    fn write_record(&self, out: &mut impl Write, key: &DocumentKey) -> io::Result<()> {
        let mut record = Vec::with_capacity(32 + 4 * self.dim);
        record.extend_from_slice(key);

        for x in self.vectors[key].iter() {
            record.extend_from_slice(&x.to_le_bytes());
        }

        out.write_all(&record)?;
        out.write_all(&Sha256::digest(&record))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_records_cannot_replace_a_good_vector_or_the_legacy_index() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("index");
        std::fs::write(&base, b"legacy").unwrap();
        let open = || Cache::open(Some(base.clone()), "model", 2);

        let mut cache = open();
        let values: Arc<[f32]> = Arc::from([0., 1.]);
        cache.insert([1; 32], values.clone());
        cache.insert([2; 32], values.clone());
        cache.save().unwrap();

        let path = cache.path.unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &bytes).unwrap();

        let mut recovered = open();
        assert_eq!(recovered.vectors.len(), 1);
        let missing = if recovered.get(&[1; 32]).is_none() {
            [1; 32]
        } else {
            [2; 32]
        };
        recovered.insert(missing, values.clone());
        recovered.save().unwrap();
        assert_eq!(open().get(&missing), Some(values));

        std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
        assert!(open().get(&missing).is_none());
        assert_eq!(std::fs::read(base).unwrap(), b"legacy");
    }
}
