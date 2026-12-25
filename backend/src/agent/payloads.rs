//! Store completed tool payloads before the journal commits their references.
use crate::Result;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

pub(super) fn persist(req: &Value) -> Result<Value> {
    let text = req["payload"]
        .as_str()
        .ok_or("expected serialized output")?;
    let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
    let root = Path::new(".outputs");
    fs::create_dir_all(root)?;
    if root.symlink_metadata()?.is_symlink() {
        return Err("invalid output directory".into());
    }
    let destination = root.join(&digest);
    if destination.exists() {
        if destination.symlink_metadata()?.is_symlink()
            || fs::read(&destination)? != text.as_bytes()
        {
            return Err("damaged journal payload".into());
        }
    } else {
        let mut temporary = tempfile::NamedTempFile::new_in(root)?;
        temporary.write_all(text.as_bytes())?;
        temporary.as_file().sync_all()?;
        temporary.persist(&destination)?;
        #[cfg(unix)]
        {
            File::open(root)?.sync_all()?;
            File::open(".")?.sync_all()?;
        }
    }
    Ok(json!(digest))
}

// Retain filename order and JSON bytes for provider-specific and large numeric values.
pub(super) fn examples(req: &Value) -> Result<Value> {
    let mut remaining = 8 * 1024 * 1024;
    let mut files = Vec::new();
    for name in req["files"].as_array().ok_or("missing files")? {
        let path = Path::new(name.as_str().ok_or("invalid dataset file")?);
        if path.file_name() != Some(path.as_os_str()) || !path.symlink_metadata()?.is_file() {
            return Err("expected a dataset file".into());
        }
        let mut data = String::new();
        File::open(path)?
            .take(remaining + 1)
            .read_to_string(&mut data)?;
        remaining = remaining
            .checked_sub(data.len() as u64)
            .ok_or("dataset page too large")?;
        files.push(Value::String(data));
    }
    Ok(Value::Array(files))
}
