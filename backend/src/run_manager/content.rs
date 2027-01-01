//! Verified content-addressed reads, shared history storage, and torn-line quarantine.
use super::payloads::{reject_symlink, sha256_hex, write_atomic_synced};
use crate::session_files::{directory, regular, valid_digest};
use rustix::fs::{openat, Mode, OFlags};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Reads and verifies a content-addressed file under `dir` without following symlinks.
pub fn read_verified_content(dir: &Path, digest: &str, is_message: bool) -> io::Result<String> {
    if !valid_digest(digest) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid journal reference",
        ));
    }

    let folder = directory(dir)?;
    let name = if is_message {
        format!("{digest}.json")
    } else {
        digest.to_owned()
    };

    let mut file = regular(&folder, &name)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;

    if sha256_hex(&bytes) != digest {
        let kind = if is_message { "message" } else { "payload" };

        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Damaged journal {kind}"),
        ));
    }

    String::from_utf8(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf8"))
}

/// Stores messages in `.runs/<chat>/.messages/<sha256>.json`, recording newly created paths.
pub fn store_shared_messages(
    messages_dir: &Path,
    messages: &[Value],
    created: &mut Vec<PathBuf>,
) -> io::Result<Vec<String>> {
    if messages.is_empty() {
        return Ok(Vec::new());
    }

    fs::create_dir_all(messages_dir)?;
    reject_symlink(messages_dir, "invalid messages directory")?;

    let mut refs = Vec::with_capacity(messages.len());

    for message in messages {
        let json = serde_json::to_string(message)?;
        let digest = sha256_hex(json.as_bytes());
        let path = messages_dir.join(format!("{digest}.json"));

        if path.exists() {
            reject_symlink(&path, "invalid shared message")?;
        } else {
            write_atomic_synced(&path, json.as_bytes())?;
            created.push(path);
        }

        refs.push(digest);
    }

    Ok(refs)
}

/// Reads complete newline-terminated lines from `events.jsonl`, quarantining any torn tail.
pub fn read_complete_lines(run_dir: &Path, max_bytes: usize) -> io::Result<Vec<String>> {
    let folder = directory(run_dir)?;
    let mut file = match regular(&folder, "events.jsonl") {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    let size = file.metadata()?.len() as usize;
    if size > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "journal exceeds size limit",
        ));
    }

    let mut bytes = Vec::with_capacity(size);
    file.read_to_end(&mut bytes)?;

    if !bytes.is_empty() && !bytes.ends_with(b"\n") {
        let complete_len = bytes
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |index| index + 1);

        truncate_events_file(&folder, complete_len as u64)?;
        bytes.truncate(complete_len);
    }

    let text = String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid journal utf8"))?;

    Ok(text
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect())
}

fn truncate_events_file(folder: &File, len: u64) -> io::Result<()> {
    let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let file = File::from(openat(folder, "events.jsonl", flags, Mode::empty())?);

    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "events.jsonl is not a regular file",
        ));
    }

    file.set_len(len)?;
    file.sync_all()?;

    Ok(())
}
