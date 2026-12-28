//! Offline comparison of completed journal snapshots. Never repair or append.
use crate::session_files::{directory, regular, subdirectory, valid_id};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct Checkpoint {
    id: String,
    #[serde(rename = "chatId")]
    chat_id: String,
    status: String,
}

#[derive(Deserialize)]
struct Entry<'a> {
    kind: &'a str,
    #[serde(borrow)]
    chunk: Option<&'a RawValue>,
}

fn bounded_reader(folder: &File, name: &str) -> io::Result<BufReader<impl Read>> {
    let file = regular(folder, name)?;
    if file.metadata()?.len() > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }

    Ok(BufReader::new(file.take(MAX_BYTES + 1)))
}

fn open_run(root: &Path, chat: &str, run: &str) -> io::Result<File> {
    if !valid_id(chat) || !valid_id(run) {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let runs = subdirectory(&directory(root)?, ".runs")?;
    let folder = subdirectory(&subdirectory(&runs, chat)?, run)?;
    let checkpoint = bounded_reader(&folder, "run.json")?;
    let record: Checkpoint = serde_json::from_reader(checkpoint)?;

    if record.id != run || record.chat_id != chat {
        return Err(io::ErrorKind::InvalidData.into());
    }

    match record.status.as_str() {
        "completed" | "failed" | "interrupted" | "stopped" => Ok(folder),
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
    let folder = open_run(root, chat, run)?;
    let mut reader = bounded_reader(&folder, "events.jsonl")?;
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
            "tool" => continue,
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
