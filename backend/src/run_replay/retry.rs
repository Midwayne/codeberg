//! Compare the exact bytes fingerprinted by the owning agent, before history expansion.
use super::{open_run, read_chunks};
use crate::platform::Dir;
use crate::session_files::{lock_session_directory, valid_digest, valid_id};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub enum RetryIdentity {
    Same,
    Conflict,
}

/// Compare a settled checkpoint only. Neither a mismatch nor a read failure
/// authorizes starting work. The caller still needs the live admission owner.
pub fn compare_retry(
    root: &Path,
    chat: &str,
    request: &str,
    sent: &str,
) -> io::Result<RetryIdentity> {
    let project = lock_session_directory(root)?;

    match matching_run(&project, chat, request, sent)? {
        Some(_) => Ok(RetryIdentity::Same),
        None => Ok(RetryIdentity::Conflict),
    }
}

/// Read a matching retry under one project lock. A conflict returns None,
/// distinct from a matching request already at the end of its stream.
pub fn retry_chunks(
    root: &Path,
    chat: &str,
    request: &str,
    sent: &str,
    after: usize,
) -> io::Result<Option<Vec<Box<RawValue>>>> {
    let project = lock_session_directory(root)?;
    let Some(folder) = matching_run(&project, chat, request, sent)? else {
        return Ok(None);
    };

    read_chunks(&folder, after).map(Some)
}

fn matching_run(root: &Dir, chat: &str, request: &str, sent: &str) -> io::Result<Option<Dir>> {
    if !valid_id(chat) || !valid_id(request) {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let key = Sha256::digest(format!("{chat}:{request}"));
    let id = format!("{key:x}");
    let (folder, checkpoint) = open_run(root, chat, &id[..32])?;

    if checkpoint.request_id.as_deref() != Some(request) {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let fingerprint = checkpoint
        .fingerprint
        .filter(|value| valid_digest(value))
        .ok_or(io::ErrorKind::InvalidData)?;

    if fingerprint == format!("{:x}", Sha256::digest(sent)) {
        Ok(Some(folder))
    } else {
        Ok(None)
    }
}
