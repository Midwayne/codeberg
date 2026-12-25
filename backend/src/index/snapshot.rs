//! Disposable parse results. Never publish saved paths without walking the
//! project again and checking the bytes that supply each chunk body.
use super::{Index, Source};
use crate::workspace::Repo;
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

// Bump when parsing rules, graph extraction or the disk format change.
const VERSION: u32 = 1;

#[derive(Default)]
pub(super) struct Saved {
    pub next_id: u64,
    pub files: BTreeMap<PathBuf, Source>,
}

fn header(repos: &[Repo], graph: bool) -> io::Result<Vec<u8>> {
    Ok(serde_json::to_vec(&(VERSION, repos, graph))?)
}

impl Saved {
    pub fn load(path: &Path, repos: &[Repo], graph: bool) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let (checksum, payload) = bytes.split_at_checked(32)?;
        let mut hash = Sha256::new();
        hash.update(header(repos, graph).ok()?);
        hash.update(payload);
        if hash.finalize()[..] != *checksum {
            return None;
        }

        let (next_id, files) = serde_json::from_slice(payload).ok()?;
        Some(Self { next_id, files })
    }

    pub fn restore(&mut self, path: &Path, digest: [u8; 32], data: &str) -> Option<Source> {
        let mut source = self.files.remove(path)?;
        if source.digest != digest {
            return None;
        }

        for chunk in &mut source.chunks {
            chunk.body = data.get(chunk.range.clone())?.to_owned();
        }
        Some(source)
    }
}

impl Index {
    pub(super) fn save_parsed(&self, path: &Path, repos: &[Repo], graph: bool) -> io::Result<()> {
        let files: BTreeMap<_, _> = self.files.iter().map(|(p, f)| (p, f.as_ref())).collect();
        let payload = serde_json::to_vec(&(self.next_id, files))?;
        let mut hash = Sha256::new();
        hash.update(header(repos, graph)?);
        hash.update(&payload);

        let stopped = self.stopped.lock().unwrap();
        if *stopped {
            return Ok(());
        }

        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&hash.finalize())?;
        temp.write_all(&payload)?;
        temp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

// Keep the parser's static labels without leaking strings from disk.
pub(super) fn kind<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    let value = <&str>::deserialize(d)?;
    [
        "function",
        "method",
        "class",
        "struct",
        "interface",
        "file",
        "key",
        "section",
        "window",
        "inherits",
        "references",
        "contains",
    ]
    .into_iter()
    .find(|k| *k == value)
    .ok_or_else(|| serde::de::Error::custom("unknown cached kind"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn unchanged_restart_restores_calls_and_document_ranges_without_rewriting_cache() {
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

        let start = || {
            Index::default()
                .refresh_changed(&repos, &Default::default(), Some(&path), true)
                .unwrap()
        };
        start();
        let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1234567890);
        fs::File::open(&path).unwrap().set_modified(stamp).unwrap();

        let restored = start();
        assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), stamp);
        let document = &restored.files[&root.join("data.json")];
        assert_eq!(document.chunks[1].body, r#""β": 2"#);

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
