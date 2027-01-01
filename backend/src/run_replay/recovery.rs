//! Offline recovery of interrupted run journals under the project lock.
use super::terminal::{recovery_chunks, RESTART_ERROR_TEXT};
use super::{bounded_reader, verify_output, Entry, MAX_BYTES};
use crate::session_files::{lock_session_directory, regular, subdirectory, valid_id};
use rustix::fs::{openat, Mode, OFlags};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use tempfile::NamedTempFile;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveredRun {
    pub status: String,
    pub error: Option<String>,
    pub finished_at: Option<i64>,
    pub chunks: Vec<Value>,
    pub modified: bool,
}

/// Settles an interrupted `"running"` journal on an isolated project copy while
/// holding the project directory lock. Already-settled journals are returned
/// unchanged. Never invoke this against a store with an active live writer.
pub fn recover_run(
    root: &Path,
    chat: &str,
    run: &str,
    finished_at: i64,
) -> io::Result<RecoveredRun> {
    if !valid_id(chat) || !valid_id(run) {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let project = lock_session_directory(root)?;
    let runs = subdirectory(&project, ".runs")?;
    let chat_dir = subdirectory(&runs, chat)?;
    let folder = subdirectory(&chat_dir, run)?;

    let mut checkpoint = read_checkpoint(&folder, chat, run)?;
    let status = checkpoint
        .get("status")
        .and_then(Value::as_str)
        .ok_or(io::ErrorKind::InvalidData)?
        .to_owned();

    if status != "running" {
        return settled_result(&folder, status, &checkpoint);
    }

    let (mut chunks, mut remaining) = read_and_quarantine_events(&folder)?;
    let added = recovery_chunks(&chunks);

    if !added.is_empty() {
        let encoded = encode_chunk_lines(&added, &mut remaining)?;
        append_events(&folder, &encoded)?;
        chunks.extend(added);
    }

    checkpoint.insert("status".into(), Value::String("interrupted".into()));
    checkpoint.insert("finishedAt".into(), Value::from(finished_at));
    checkpoint.insert("error".into(), Value::String(RESTART_ERROR_TEXT.into()));

    let run_path = root.join(".runs").join(chat).join(run);
    replace_checkpoint(&folder, &run_path, &checkpoint)?;

    Ok(RecoveredRun {
        status: "interrupted".into(),
        error: Some(RESTART_ERROR_TEXT.into()),
        finished_at: Some(finished_at),
        chunks,
        modified: true,
    })
}

fn read_checkpoint(folder: &File, chat: &str, run: &str) -> io::Result<Map<String, Value>> {
    let mut limit = MAX_BYTES;
    let reader = bounded_reader(folder, "run.json", &mut limit)?;
    let value: Value = serde_json::from_reader(reader)?;
    let object = value.as_object().ok_or(io::ErrorKind::InvalidData)?.clone();

    let id_ok = object.get("id").and_then(Value::as_str) == Some(run);
    let chat_ok = object.get("chatId").and_then(Value::as_str) == Some(chat);

    if !id_ok || !chat_ok {
        return Err(io::ErrorKind::InvalidData.into());
    }

    Ok(object)
}

fn settled_result(
    folder: &File,
    status: String,
    checkpoint: &Map<String, Value>,
) -> io::Result<RecoveredRun> {
    if !matches!(
        status.as_str(),
        "completed" | "failed" | "interrupted" | "stopped"
    ) {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let (chunks, _) = parse_existing_events(folder, false)?;

    Ok(RecoveredRun {
        status,
        error: checkpoint
            .get("error")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        finished_at: checkpoint.get("finishedAt").and_then(Value::as_i64),
        chunks,
        modified: false,
    })
}

fn read_and_quarantine_events(folder: &File) -> io::Result<(Vec<Value>, u64)> {
    parse_existing_events(folder, true)
}

fn parse_existing_events(folder: &File, quarantine_tail: bool) -> io::Result<(Vec<Value>, u64)> {
    let mut remaining = MAX_BYTES;
    let mut bytes = match read_events_bytes(folder, &mut remaining)? {
        Some(bytes) => bytes,
        None => return Ok((Vec::new(), remaining)),
    };

    if !bytes.is_empty() && !bytes.ends_with(b"\n") {
        if !quarantine_tail {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let complete_len = bytes
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |index| index + 1);

        truncate_events(folder, complete_len as u64)?;
        remaining += (bytes.len() - complete_len) as u64;
        bytes.truncate(complete_len);
    }

    let text = String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    let mut chunks = Vec::new();

    for line in text.split('\n') {
        if line.is_empty() {
            continue;
        }

        let entry: Entry<'_> = serde_json::from_str(line)?;
        match entry.kind {
            "tool" => {
                if let Some(digest) = entry.output_ref {
                    verify_output(folder, digest, &mut remaining)?;
                }
            }
            "chunk" => {
                let raw = entry.chunk.ok_or(io::ErrorKind::InvalidData)?;
                if !raw.get().starts_with('{') {
                    return Err(io::ErrorKind::InvalidData.into());
                }

                chunks.push(serde_json::from_str(raw.get())?);
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }

    Ok((chunks, remaining))
}

fn read_events_bytes(folder: &File, remaining: &mut u64) -> io::Result<Option<Vec<u8>>> {
    let file = match regular(folder, "events.jsonl") {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    let size = file.metadata()?.len();
    *remaining = remaining
        .checked_sub(size)
        .ok_or(io::ErrorKind::InvalidData)?;

    let mut bytes = Vec::with_capacity(size as usize);
    file.take(size).read_to_end(&mut bytes)?;

    Ok(Some(bytes))
}

fn truncate_events(folder: &File, len: u64) -> io::Result<()> {
    let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let file = File::from(openat(folder, "events.jsonl", flags, Mode::empty())?);

    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    file.set_len(len)?;
    file.sync_all()?;

    Ok(())
}

fn encode_chunk_lines(chunks: &[Value], remaining: &mut u64) -> io::Result<Vec<u8>> {
    let mut encoded = Vec::new();

    for chunk in chunks {
        let mut line = serde_json::to_vec(&json!({ "kind": "chunk", "chunk": chunk }))?;
        line.push(b'\n');

        *remaining = remaining
            .checked_sub(line.len() as u64)
            .ok_or(io::ErrorKind::InvalidData)?;

        encoded.extend_from_slice(&line);
    }

    Ok(encoded)
}

/// Appends recovery entries, syncs, and closes the file handle before returning
/// so a subsequent checkpoint replacement failure never leaves an open descriptor.
fn append_events(folder: &File, encoded: &[u8]) -> io::Result<()> {
    let flags =
        OFlags::WRONLY | OFlags::CREATE | OFlags::APPEND | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let mode = Mode::from_raw_mode(0o600);
    let mut file = File::from(openat(folder, "events.jsonl", flags, mode)?);

    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    file.write_all(encoded)?;
    file.sync_all()?;

    Ok(())
}

fn replace_checkpoint(
    folder: &File,
    run_path: &Path,
    checkpoint: &Map<String, Value>,
) -> io::Result<()> {
    let bytes = serde_json::to_vec(checkpoint)?;
    let mut temp = NamedTempFile::new_in(run_path)?;

    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(run_path.join("run.json"))
        .map_err(|error| error.error)?;

    folder.sync_all()?;

    Ok(())
}
