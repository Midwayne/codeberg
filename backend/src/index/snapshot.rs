//! Disposable parse results. Never publish saved paths without walking the
//! project again and checking the file each source was parsed from.
//!
//! The snapshot is a compact binary file guarded by a checksum over the
//! format version, the project's roots and the graph setting.

use super::{Index, Source};
use crate::workspace::Repo;
use serde::{Deserialize, Deserializer};
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use xxhash_rust::xxh3::Xxh3;

// Bump when parsing rules, graph extraction or the disk format change.
const VERSION: u32 = 3;
const CHECKSUM_BYTES: usize = 16;

#[derive(Default)]
pub(super) struct Saved {
    pub next_id: u64,
    pub files: HashMap<PathBuf, Source>,
}

fn checksum(repos: &[Repo], graph: bool, payload: &[u8]) -> io::Result<[u8; CHECKSUM_BYTES]> {
    let mut hash = Xxh3::new();
    hash.update(&serde_json::to_vec(&(VERSION, repos, graph))?);
    hash.update(payload);

    Ok(hash.digest128().to_le_bytes())
}

impl Saved {
    pub fn load(path: &Path, repos: &[Repo], graph: bool) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let (expected, payload) = bytes.split_at_checked(CHECKSUM_BYTES)?;

        if checksum(repos, graph, payload).ok()? != expected {
            return None;
        }

        let (next_id, files): (u64, Vec<(PathBuf, Source)>) = postcard::from_bytes(payload).ok()?;

        Some(Self {
            next_id,
            files: files.into_iter().collect(),
        })
    }
}

/// Give a saved source's chunks the file's current text.
/// Chunks loaded from disk each own their repository key and path; they
/// share one copy again, as freshly parsed chunks do.
pub(super) fn restore(mut source: Source, text: &Arc<str>) -> Option<Source> {
    let shared = source
        .file
        .as_ref()
        .or(source.chunks.first())
        .map(|chunk| (chunk.repo.clone(), chunk.path.clone()));

    for chunk in source.chunks.iter_mut().chain(source.file.as_mut()) {
        let body = text.get(chunk.range.clone())?;

        chunk.key = crate::embeddings::document_key(body);
        chunk.text = text.clone();

        if let Some((repo, path)) = &shared {
            chunk.repo = repo.clone();
            chunk.path = path.clone();
        }
    }

    Some(source)
}

impl Index {
    pub(super) fn save_parsed(&self, path: &Path, repos: &[Repo], graph: bool) -> io::Result<()> {
        let files: Vec<_> = self.files.iter().map(|(p, f)| (p, f.as_ref())).collect();
        let payload = postcard::to_stdvec(&(self.next_id, files)).map_err(io::Error::other)?;
        let digest = checksum(repos, graph, &payload)?;

        let Ok(_permit) = self.stopped.permit() else {
            return Ok(());
        };

        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;

        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&digest)?;
        temp.write_all(&payload)?;
        temp.persist(path).map_err(|e| e.error)?;

        Ok(())
    }
}

// Keep the parser's static labels without leaking strings from disk.
pub(super) fn kind<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    let value = <&str>::deserialize(d)?;

    super::label(value, &super::LABELS)
        .filter(|known| *known == value)
        .ok_or_else(|| serde::de::Error::custom("unknown cached kind"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::watch::Changes;
    use std::fs;

    #[test]
    fn unchanged_restart_restores_calls_and_document_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("snapshot");
        let repos = [Repo {
            key: "app".into(),
            root: root.clone(),
        }];
        fs::write(
            root.join("lib.rs"),
            "fn run() { target(); }\nfn target() {}",
        )
        .unwrap();
        fs::write(root.join("data.json"), r#"{"α": 1, "β": 2}"#).unwrap();

        let first = Index::default()
            .scan(&repos, &Changes::everything())
            .unwrap();
        first.save_parsed(&path, &repos, true).unwrap();

        let saved = Saved::load(&path, &repos, true).unwrap();
        let (restored, changed) = Index::default()
            .scan_with(&repos, &Changes::everything(), saved)
            .unwrap();
        assert!(!changed);

        let document = &restored.files[&root.join("data.json")];
        assert_eq!(document.chunks[1].body(), r#""β": 2"#);

        let args = serde_json::json!({"name": "target", "direction": "in"});
        let hops = restored.graph("trace_path", &args, &repos).unwrap();
        assert_eq!(hops[0]["src_name"], "run");
    }

    #[test]
    fn cache_checks_project_identity_graph_mode_and_integrity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snapshot");
        let mut repos = [Repo {
            key: "app".into(),
            root: dir.path().to_owned(),
        }];
        let index = Index::default();
        index.save_parsed(&path, &repos, true).unwrap();

        assert!(Saved::load(&path, &repos, true).is_some());
        assert!(Saved::load(&path, &repos, false).is_none());
        repos[0].key = "other".into();
        assert!(Saved::load(&path, &repos, true).is_none());

        index.save_parsed(&path, &repos, true).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes[0] ^= 1;
        fs::write(&path, bytes).unwrap();
        assert!(Saved::load(&path, &repos, true).is_none());
    }
}
