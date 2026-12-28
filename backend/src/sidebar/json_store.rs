use super::{summaries, Candidate, Metadata};
use crate::session_files::{json_directory, regular, subdirectory};
use serde::Deserialize;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

#[derive(Deserialize)]
struct Sidecar {
    version: String,
    meta: Metadata,
}

/// Never create metadata or touch a database while comparing the two readers.
pub fn json_rows(dir: &Path) -> io::Result<Value> {
    Ok(summaries(json_candidates(dir)?))
}

pub(crate) fn json_candidates(dir: &Path) -> io::Result<Vec<Candidate>> {
    let store = json_directory(dir)?;
    let cache = subdirectory(&store, ".meta").ok();
    let mut rows = Vec::new();

    // A single pass bounds fallback to one buffered transcript at a time.
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let Some(name) = name.to_str().filter(|file| file.ends_with(".json")) else {
            continue;
        };
        if let Some(meta) = metadata(&store, cache.as_ref(), name) {
            rows.push((name.to_owned(), meta));
        }
    }

    // Node readdir sorts filenames before a stable descending timestamp sort.
    rows.sort_by(|(left, a), (right, b)| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| left.cmp(right))
    });

    Ok(rows
        .into_iter()
        .filter_map(|(_, row)| row.candidate())
        .collect())
}

fn metadata(store: &File, cache: Option<&File>, name: &str) -> Option<Metadata> {
    let chat = regular(store, name).ok()?;
    let info = chat.metadata().ok()?;
    let nanos = i128::from(info.mtime()) * 1_000_000_000 + i128::from(info.mtime_nsec());
    let version = format!("{}:{}:{nanos}", info.ino(), info.size());
    let id = name.strip_suffix(".json")?;

    if let Some(sidecar) = cache.and_then(|dir| cached(dir, name)) {
        if sidecar.version == version && sidecar.meta.id == id && sidecar.meta.turns.is_some() {
            return Some(sidecar.meta);
        }
    }

    let mut meta: Metadata = serde_json::from_reader(BufReader::new(chat)).ok()?;
    meta.turns = meta.messages;
    (meta.id == id).then_some(meta)
}

fn cached(cache: &File, name: &str) -> Option<Sidecar> {
    let file = regular(cache, name).ok()?;
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 1024 * 1024 {
        return None;
    }

    serde_json::from_slice(&bytes).ok()
}
