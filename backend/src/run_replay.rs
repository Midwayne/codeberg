//! Offline comparison of completed journal snapshots. Never repair or append.
use crate::platform::Dir;
use crate::session_files::{lock_session_directory, regular, subdirectory, valid_digest, valid_id};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

mod recovery;
mod retry;
mod salvage;
mod terminal;

pub use recovery::{recover_run, RecoveredRun};
pub use retry::{compare_retry, retry_chunks, RetryIdentity};

const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct Checkpoint {
    id: String,
    #[serde(rename = "chatId")]
    chat_id: String,
    status: String,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    fingerprint: Option<String>,
}

#[derive(Deserialize)]
struct Entry<'a> {
    kind: &'a str,
    #[serde(borrow)]
    chunk: Option<&'a RawValue>,
    #[serde(borrow, rename = "outputRef", default, deserialize_with = "reference")]
    output_ref: Option<&'a str>,
}

// An absent reference means an inline result. An explicit null is malformed.
fn reference<'de, D: Deserializer<'de>>(input: D) -> Result<Option<&'de str>, D::Error> {
    <&str>::deserialize(input).map(Some)
}

fn verify_output(folder: &Dir, digest: &str, remaining: &mut u64) -> io::Result<()> {
    if !valid_digest(digest) {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let outputs = subdirectory(folder, ".outputs")?;
    let mut reader = bounded_reader(&outputs, digest, remaining)?;

    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;

    if format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err(io::ErrorKind::InvalidData.into());
    }

    serde_json::from_slice::<&RawValue>(&bytes)?;
    Ok(())
}

fn bounded_reader(
    folder: &Dir,
    name: &str,
    remaining: &mut u64,
) -> io::Result<BufReader<impl Read>> {
    let file = regular(folder, name)?;
    let size = file.metadata()?.len();
    *remaining = remaining
        .checked_sub(size)
        .ok_or(io::ErrorKind::InvalidData)?;

    Ok(BufReader::new(file.take(size)))
}

fn open_run(root: &Dir, chat: &str, run: &str) -> io::Result<(Dir, Checkpoint)> {
    if !valid_id(chat) || !valid_id(run) {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let runs = subdirectory(root, ".runs")?;
    let folder = subdirectory(&subdirectory(&runs, chat)?, run)?;
    let mut limit = MAX_BYTES;
    let checkpoint = bounded_reader(&folder, "run.json", &mut limit)?;
    let record: Checkpoint = serde_json::from_reader(checkpoint)?;

    if record.id != run || record.chat_id != chat {
        return Err(io::ErrorKind::InvalidData.into());
    }

    match record.status.as_str() {
        "completed" | "failed" | "interrupted" | "stopped" => Ok((folder, record)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// Read only the suffix of a settled run on an isolated copy. Tool rows are
/// excluded from the cursor. The owning runtime must handle live subscriptions.
pub fn settled_chunks(
    root: &Path,
    chat: &str,
    run: &str,
    after: usize,
) -> io::Result<Vec<Box<RawValue>>> {
    let project = lock_session_directory(root)?;
    let (folder, _) = open_run(&project, chat, run)?;

    read_chunks(&folder, after)
}

fn read_chunks(folder: &Dir, after: usize) -> io::Result<Vec<Box<RawValue>>> {
    // Count each expanded reference, even when several rows use the same file.
    let mut remaining = MAX_BYTES;
    let mut reader = bounded_reader(folder, "events.jsonl", &mut remaining)?;
    let mut line = String::new();
    let mut chunks = Vec::new();
    let mut count = 0;

    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }

        let complete = line.strip_suffix('\n').ok_or(io::ErrorKind::InvalidData)?;
        if complete.is_empty() {
            continue;
        }

        let entry: Entry<'_> = serde_json::from_str(complete)?;
        match entry.kind {
            "tool" => {
                if let Some(digest) = entry.output_ref {
                    verify_output(folder, digest, &mut remaining)?;
                }
            }
            "chunk" => {
                let chunk = entry.chunk.ok_or(io::ErrorKind::InvalidData)?;
                if !chunk.get().starts_with('{') {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                if count >= after {
                    chunks.push(chunk.to_owned());
                }
                count += 1;
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }

    if after > count {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    Ok(chunks)
}
