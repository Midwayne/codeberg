use super::Metadata;
use rustix::fs::{openat, Mode, OFlags};
use serde::Deserialize;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

#[derive(Deserialize)]
struct Sidecar {
    version: String,
    meta: Metadata,
}

/// Never create metadata or touch a database while comparing the two readers.
pub fn json_rows(dir: &Path) -> io::Result<Value> {
    if dir.join("sessions.sqlite").try_exists()? {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let store = File::from(rustix::fs::open(
        dir,
        FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?);
    let cache = openat(&store, ".meta", FLAGS | OFlags::DIRECTORY, Mode::empty())
        .ok()
        .map(File::from);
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

    Ok(Value::Array(
        rows.into_iter()
            .filter_map(|(_, row)| row.summary())
            .collect(),
    ))
}

fn metadata(store: &File, cache: Option<&File>, name: &str) -> Option<Metadata> {
    let chat = regular(store, name)?;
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
    let file = regular(cache, name)?;
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 1024 * 1024 {
        return None;
    }

    serde_json::from_slice(&bytes).ok()
}

fn regular(dir: &File, name: &str) -> Option<File> {
    let file = File::from(openat(dir, name, FLAGS, Mode::empty()).ok()?);
    file.metadata().ok()?.is_file().then_some(file)
}
