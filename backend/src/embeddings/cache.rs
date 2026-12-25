// Store only body digests and normalized vectors. A Rust sidecar never overwrites
// a legacy index. Model changes and corrupt records cause fresh inference.
use super::DocumentKey;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, BufWriter, Read, Write},
    path::PathBuf,
    sync::Arc,
};

pub struct Cache {
    path: Option<PathBuf>,
    header: [u8; 32],
    dim: usize,
    vectors: HashMap<DocumentKey, Arc<[f32]>>,
    dirty: bool,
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
            dirty: false,
        };

        if cache.load().is_err() {
            cache.vectors.clear();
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

        let mut input = BufReader::new(File::open(path)?);
        let mut header = [0; 32];
        input.read_exact(&mut header)?;
        if header != self.header {
            return Ok(());
        }

        let mut record = vec![0u8; 32 + self.dim * 4];
        let mut checksum = [0u8; 32];

        while input.read_exact(&mut record).is_ok() {
            input.read_exact(&mut checksum)?;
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

        Ok(())
    }

    pub fn get(&self, key: &DocumentKey) -> Option<Arc<[f32]>> {
        self.vectors.get(key).cloned()
    }

    pub fn insert(&mut self, key: DocumentKey, values: Arc<[f32]>) {
        self.dirty = true;
        self.vectors.insert(key, values);
    }

    pub fn save(&mut self) -> io::Result<()> {
        self.vectors.retain(|_, v| Arc::strong_count(v) > 1);

        let Some(path) = &self.path else {
            return Ok(());
        };
        if !self.dirty {
            return Ok(());
        }

        let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
        std::fs::create_dir_all(parent)?;
        let temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut out = BufWriter::new(&temp);
        out.write_all(&self.header)?;

        for (key, values) in &self.vectors {
            let mut record = Vec::with_capacity(32 + 4 * self.dim);
            record.extend_from_slice(key);
            for x in values.iter() {
                record.extend_from_slice(&x.to_le_bytes());
            }
            out.write_all(&record)?;
            out.write_all(&Sha256::digest(&record))?;
        }

        out.flush()?;
        drop(out);
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|e| e.error)?;

        self.dirty = false;

        Ok(())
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
