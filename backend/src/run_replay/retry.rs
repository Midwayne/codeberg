//! Compare the exact bytes fingerprinted by the owning agent, before history expansion.
use super::open_run;
use crate::session_files::{valid_digest, valid_id};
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
    if !valid_id(chat) || !valid_id(request) {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let key = Sha256::digest(format!("{chat}:{request}"));
    let id = format!("{key:x}");
    let (_, checkpoint) = open_run(root, chat, &id[..32])?;

    if checkpoint.request_id.as_deref() != Some(request) {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let fingerprint = checkpoint
        .fingerprint
        .filter(|value| valid_digest(value))
        .ok_or(io::ErrorKind::InvalidData)?;

    if fingerprint == format!("{:x}", Sha256::digest(sent)) {
        Ok(RetryIdentity::Same)
    } else {
        Ok(RetryIdentity::Conflict)
    }
}
