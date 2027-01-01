//! Blocking group-commit, handle-release, and journal reader I/O helpers.
use super::content::{read_complete_lines, read_verified_content};
use super::payloads::encode_offloaded_line;
use super::types::{JournalEntry, RunRecord};
use crate::session_files::{directory, regular};
use rustix::fs::{openat, Mode, OFlags};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::{oneshot, watch, Mutex as AsyncMutex};

pub(super) const LIMIT_ERROR: &str =
    "Search run reached its 32 MiB journal limit. Narrow the investigation.";

pub(super) struct PendingWrite {
    pub(super) line: String,
    pub(super) logical_bytes: usize,
    pub(super) tx: oneshot::Sender<io::Result<()>>,
}

pub(super) struct QueueState {
    pub(super) pending: Vec<PendingWrite>,
    pub(super) flushing: bool,
    pub(super) closed: bool,
    pub(super) flushing_tx: watch::Sender<bool>,
}

pub(super) struct WriterState {
    pub(super) file: Option<File>,
    pub(super) bytes: usize,
    pub(super) stored_outputs: HashSet<String>,
    pub(super) created_messages: Vec<PathBuf>,
}

pub(super) struct JournalInner {
    pub(super) directory: PathBuf,
    pub(super) max_bytes: usize,
    pub(super) queue: Mutex<QueueState>,
    pub(super) commit_gate: AsyncMutex<()>,
    pub(super) writer: Arc<Mutex<WriterState>>,
}

pub(super) async fn flush_loop(inner: Arc<JournalInner>) {
    struct FlushGuard(Arc<JournalInner>);
    impl Drop for FlushGuard {
        fn drop(&mut self) {
            let mut queue = self.0.queue.lock().unwrap_or_else(|e| e.into_inner());
            if queue.flushing {
                queue.flushing = false;
                queue.flushing_tx.send_replace(false);
            }
        }
    }

    let _guard = FlushGuard(Arc::clone(&inner));

    loop {
        let batch = {
            let mut queue = inner.queue.lock().unwrap_or_else(|e| e.into_inner());
            if queue.pending.is_empty() {
                queue.flushing = false;
                queue.flushing_tx.send_replace(false);
                break;
            }

            std::mem::take(&mut queue.pending)
        };

        let _gate = inner.commit_gate.lock().await;
        let inner_clone = Arc::clone(&inner);
        let _ =
            tokio::task::spawn_blocking(move || commit_batch_blocking(&inner_clone, batch)).await;
    }
}

fn commit_batch_blocking(inner: &JournalInner, batch: Vec<PendingWrite>) {
    let mut writer = inner.writer.lock().unwrap_or_else(|e| e.into_inner());
    let mut accepted = Vec::with_capacity(batch.len());
    let mut projected = writer.bytes;

    for pending in batch {
        if projected.saturating_add(pending.logical_bytes) > inner.max_bytes {
            let _ = pending
                .tx
                .send(Err(io::Error::new(io::ErrorKind::InvalidData, LIMIT_ERROR)));
            continue;
        }

        projected += pending.logical_bytes;
        accepted.push(pending);
    }

    if accepted.is_empty() {
        return;
    }

    let result = write_and_sync_batch(&inner.directory, &mut writer, &accepted);
    let closed = inner.queue.lock().unwrap_or_else(|e| e.into_inner()).closed;

    match result {
        Ok(()) => {
            if closed {
                writer.file = None;
            }

            for pending in accepted {
                writer.bytes += pending.logical_bytes;
                let _ = pending.tx.send(Ok(()));
            }
        }
        Err(error) => {
            writer.file = None;
            let kind = error.kind();
            let message = error.to_string();

            for pending in accepted {
                let _ = pending.tx.send(Err(io::Error::new(kind, message.clone())));
            }
        }
    }
}

fn write_and_sync_batch(
    run_dir: &Path,
    writer: &mut WriterState,
    batch: &[PendingWrite],
) -> io::Result<()> {
    let mut payload = String::new();

    for pending in batch {
        let encoded = encode_offloaded_line(
            run_dir,
            &mut writer.stored_outputs,
            &pending.line,
            pending.logical_bytes,
        )?;
        payload.push_str(&encoded);
    }

    if writer.file.is_none() {
        writer.file = Some(open_events_append(run_dir)?);
    }

    let file = writer
        .file
        .as_mut()
        .ok_or_else(|| io::Error::other("missing journal file handle"))?;

    file.write_all(payload.as_bytes())?;
    file.sync_all()?;

    Ok(())
}

fn open_events_append(run_dir: &Path) -> io::Result<File> {
    let folder = directory(run_dir)?;
    let flags =
        OFlags::WRONLY | OFlags::CREATE | OFlags::APPEND | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let mode = Mode::from_raw_mode(0o600);
    let file = File::from(openat(&folder, "events.jsonl", flags, mode)?);

    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "events.jsonl is not a regular file",
        ));
    }

    Ok(file)
}

pub(super) fn read_stored_journal(
    run_dir: &Path,
    max_bytes: usize,
) -> io::Result<Option<(RunRecord, Vec<JournalEntry>, usize)>> {
    let folder = match directory(run_dir) {
        Ok(folder) => folder,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    let mut run_file = match regular(&folder, "run.json") {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    let mut json = String::new();
    run_file.read_to_string(&mut json)?;
    let record: RunRecord =
        serde_json::from_str(&json).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    let lines = read_complete_lines(run_dir, max_bytes)?;
    let outputs_dir = run_dir.join(".outputs");
    let mut entries = Vec::with_capacity(lines.len());
    let mut bytes: usize = 0;

    for line in lines {
        let mut entry = JournalEntry::from_json_line(&line)?;
        let line_bytes = decode_entry_payload(&mut entry, &outputs_dir, line.len() + 1)?;

        bytes = bytes.saturating_add(line_bytes);
        if bytes > max_bytes {
            return Err(io::Error::new(io::ErrorKind::InvalidData, LIMIT_ERROR));
        }

        entries.push(entry);
    }

    Ok(Some((record, entries, bytes)))
}

fn decode_entry_payload(
    entry: &mut JournalEntry,
    outputs_dir: &Path,
    raw_len: usize,
) -> io::Result<usize> {
    let JournalEntry::Tool(fields) = entry else {
        return Ok(raw_len);
    };

    let Some(output_ref) = fields.remove("outputRef") else {
        return Ok(raw_len);
    };

    let digest = output_ref
        .as_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid journal reference"))?;

    let raw_output = read_verified_content(outputs_dir, digest, false)?;
    let output: Value = serde_json::from_str(&raw_output)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    fields.insert("output".into(), output);

    Ok(entry.to_json_line()?.len())
}

pub(super) fn create_run_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;

    Ok(())
}

pub(super) fn messages_dir(run_dir: &Path) -> PathBuf {
    run_dir.parent().unwrap_or(run_dir).join(".messages")
}

pub(super) fn join_io_error(error: tokio::task::JoinError) -> io::Error {
    io::Error::other(format!("blocking journal task failed: {error}"))
}
