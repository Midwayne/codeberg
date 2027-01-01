//! Embedding vectors by body digest, persisted next to the project index.
//!
//! Stored vectors stay in a read-only mapping of the cache file rather than
//! process memory. Vectors no snapshot uses are kept for a while, up to a
//! cap, so switching back to a branch does not embed its bodies again.

mod file;
mod legacy;

use super::DocumentKey;
use file::{Stored, HEADER};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

// Unused vectors kept beyond the live set: at least this many, or as many as
// there are live vectors.
const MIN_SPARE: usize = 4096;

enum Location {
    Stored(u32),
    Pending(Box<[u8]>),
}

struct Entry {
    location: Location,
    // The last save at which a snapshot used this vector.
    live_at: u32,
}

pub struct Cache {
    path: Option<PathBuf>,
    legacy: Option<PathBuf>,
    header: [u8; HEADER],
    dim: usize,
    stored: Stored,
    entries: HashMap<DocumentKey, Entry>,
    // Keys inserted since the last write, in insertion order.
    pending: Vec<DocumentKey>,
    generation: u32,
}

fn with_suffix(base: &Path, suffix: &str) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(suffix);

    PathBuf::from(name)
}

impl Cache {
    /// Open the cache beside `base`. A missing, foreign or damaged file
    /// starts empty; a cache in the previous format is imported once.
    pub fn open(base: Option<PathBuf>, model: &str, dim: usize) -> Self {
        let mut cache = Self {
            path: base.as_deref().map(|base| with_suffix(base, ".rust-v2")),
            legacy: None,
            header: file::header(model, dim),
            dim,
            stored: Stored::empty(dim),
            entries: HashMap::new(),
            pending: Vec::new(),
            generation: 0,
        };

        let Some(path) = cache.path.clone() else {
            return cache;
        };

        match Stored::open(&path, &cache.header, dim) {
            Ok(stored) => cache.index(stored),
            Err(_) => cache.import(
                &with_suffix(base.as_deref().unwrap_or(&path), ".rust-v1"),
                model,
            ),
        }

        cache
    }

    /// Index every intact record; a later record for a key wins.
    fn index(&mut self, stored: Stored) {
        for record in 0..stored.len() {
            if let Some(key) = stored.verified_key(record) {
                let location = Location::Stored(record as u32);
                self.entries.insert(
                    key,
                    Entry {
                        location,
                        live_at: 0,
                    },
                );
            }
        }

        self.stored = stored;
    }

    fn import(&mut self, legacy: &Path, model: &str) {
        let Ok(vectors) = legacy::read(legacy, model, self.dim) else {
            return;
        };

        for (key, values) in vectors {
            self.insert(key, &values);
        }

        self.legacy = Some(legacy.to_owned());
    }

    pub fn contains(&self, key: &DocumentKey) -> bool {
        self.entries.contains_key(key)
    }

    pub fn vector(&self, key: &DocumentKey) -> Option<Vec<f32>> {
        let values = match &self.entries.get(key)?.location {
            Location::Stored(record) => self.stored.values(*record as usize),
            Location::Pending(values) => values,
        };

        Some(file::decode(values))
    }

    pub fn insert(&mut self, key: DocumentKey, values: &[f32]) {
        let location = Location::Pending(file::encode(values));
        let live_at = self.generation;

        if self
            .entries
            .insert(key, Entry { location, live_at })
            .is_none_or(|old| matches!(old.location, Location::Stored(_)))
        {
            self.pending.push(key);
        }
    }

    /// Persist new vectors. `live` lists the bodies the published snapshot
    /// uses; the least recently used of the rest are dropped beyond the cap.
    pub fn save<'a>(&mut self, live: impl IntoIterator<Item = &'a DocumentKey>) -> io::Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }

        self.generation += 1;
        let live = self.mark(live);
        self.evict(live);

        let Some(path) = self.path.clone() else {
            self.pending.clear();
            return Ok(());
        };

        let stale = self.stored.len() + self.pending.len() > 2 * self.entries.len();
        if stale || !self.stored.appendable() || !path.is_file() {
            self.rewrite(&path)
        } else {
            self.append(&path)
        }
    }

    /// Mark `live` keys as used now; returns how many distinct keys that was.
    fn mark<'a>(&mut self, live: impl IntoIterator<Item = &'a DocumentKey>) -> usize {
        let mut count = 0;

        for key in live {
            if let Some(entry) = self.entries.get_mut(key) {
                if entry.live_at != self.generation {
                    entry.live_at = self.generation;
                    count += 1;
                }
            }
        }

        count
    }

    fn evict(&mut self, live: usize) {
        let cap = live + live.max(MIN_SPARE);
        let excess = self.entries.len().saturating_sub(cap);

        if excess == 0 {
            return;
        }

        let mut unused: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.live_at != self.generation)
            .map(|(key, entry)| (entry.live_at, *key))
            .collect();
        unused.sort_unstable();

        for (_, key) in unused.into_iter().take(excess) {
            self.entries.remove(&key);
        }
    }

    fn append(&mut self, path: &Path) -> io::Result<()> {
        let first = self.stored.len();
        let pending = self.take_pending();

        file::append(
            path,
            pending.iter().map(|(key, values)| (key, values.as_ref())),
        )?;
        self.remap(path, pending, first)
    }

    fn rewrite(&mut self, path: &Path) -> io::Result<()> {
        let pending = self.take_pending();
        let pending_values: HashMap<_, _> = pending.iter().map(|(k, v)| (k, v.as_ref())).collect();

        let order: Vec<DocumentKey> = self.entries.keys().copied().collect();
        let records = order.iter().map(|key| {
            let values = match &self.entries[key].location {
                Location::Stored(record) => self.stored.values(*record as usize),
                Location::Pending(_) => pending_values[key],
            };
            (key, values)
        });

        let temp = file::write_temp(path, &self.header, records)?;

        // Windows refuses replacing a file with an active memory mapping.
        self.stored = Stored::empty(self.dim);
        if let Err(err) = temp.persist(path) {
            if let Ok(reopened) = Stored::open(path, &self.header, self.dim) {
                self.stored = reopened;
            }
            return Err(err.error);
        }

        if let Some(legacy) = self.legacy.take() {
            let _ = std::fs::remove_file(legacy);
        }

        for (record, key) in order.iter().enumerate() {
            if let Some(entry) = self.entries.get_mut(key) {
                entry.location = Location::Stored(record as u32);
            }
        }

        self.stored = Stored::open(path, &self.header, self.dim)?;
        Ok(())
    }

    /// Pending vectors still in use, in insertion order.
    fn take_pending(&mut self) -> Vec<(DocumentKey, Box<[u8]>)> {
        let keys = std::mem::take(&mut self.pending);

        keys.into_iter()
            .filter_map(|key| match &self.entries.get(&key)?.location {
                Location::Pending(values) => Some((key, values.clone())),
                Location::Stored(_) => None,
            })
            .collect()
    }

    /// Point appended entries at their new records and map the grown file.
    fn remap(
        &mut self,
        path: &Path,
        appended: Vec<(DocumentKey, Box<[u8]>)>,
        first: usize,
    ) -> io::Result<()> {
        for (offset, (key, _)) in appended.iter().enumerate() {
            if let Some(entry) = self.entries.get_mut(key) {
                entry.location = Location::Stored((first + offset) as u32);
            }
        }

        self.stored = Stored::open(path, &self.header, self.dim)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
