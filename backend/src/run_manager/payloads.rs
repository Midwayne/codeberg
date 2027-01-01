//! Content-addressed `.outputs/<sha256>` payload offloading and atomic synced file writes.
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use tempfile::NamedTempFile;

pub const PAYLOAD_OFFLOAD_THRESHOLD: usize = 65_536;

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn reject_symlink(path: &Path, message: &str) -> io::Result<()> {
    if path.symlink_metadata()?.is_symlink() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    }

    Ok(())
}

pub fn write_atomic_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing parent directory"))?;

    fs::create_dir_all(parent)?;
    reject_symlink(parent, "invalid parent directory")?;

    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;

    File::open(parent)?.sync_all()?;

    Ok(())
}

/// Persists a completed tool output payload to `<run_dir>/.outputs/<sha256>`.
/// Matches `backend/src/agent/payloads.rs` integrity and symlink invariants.
pub fn persist_output_payload(run_dir: &Path, payload: &str) -> io::Result<String> {
    let digest = sha256_hex(payload.as_bytes());
    let root = run_dir.join(".outputs");

    fs::create_dir_all(&root)?;
    reject_symlink(&root, "invalid output directory")?;

    let destination = root.join(&digest);
    if destination.exists() {
        reject_symlink(&destination, "damaged journal payload")?;

        if fs::read(&destination)? != payload.as_bytes() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "damaged journal payload",
            ));
        }

        return Ok(digest);
    }

    let mut temp = NamedTempFile::new_in(&root)?;
    temp.write_all(payload.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(&destination).map_err(|error| error.error)?;

    File::open(&root)?.sync_all()?;
    File::open(run_dir)?.sync_all()?;

    Ok(digest)
}

/// Offloads large completed tool outputs in-place, returning the JSONL line to write.
pub fn encode_offloaded_line(
    run_dir: &Path,
    stored_outputs: &mut HashSet<String>,
    raw_line: &str,
    logical_bytes: usize,
) -> io::Result<String> {
    if logical_bytes < PAYLOAD_OFFLOAD_THRESHOLD {
        return Ok(raw_line.to_owned());
    }

    let mut map: Map<String, Value> = serde_json::from_str(raw_line.trim_end_matches('\n'))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    let is_completed_tool = map.get("kind").and_then(Value::as_str) == Some("tool")
        && map.get("state").and_then(Value::as_str) == Some("completed")
        && map.contains_key("output");

    if !is_completed_tool {
        return Ok(raw_line.to_owned());
    }

    let output = map
        .remove("output")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing tool output"))?;
    let payload = serde_json::to_string(&output)?;
    let digest = sha256_hex(payload.as_bytes());

    if !stored_outputs.contains(&digest) {
        let written = persist_output_payload(run_dir, &payload)?;
        if written != digest {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "journal output digest mismatch",
            ));
        }

        stored_outputs.insert(digest.clone());
    }

    map.insert("outputRef".into(), Value::String(digest));

    let mut encoded = serde_json::to_string(&Value::Object(map))?;
    encoded.push('\n');

    Ok(encoded)
}
