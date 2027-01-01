//! Immutable dataset file writing and bucket listing helpers.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tempfile::NamedTempFile;

use crate::error::LearningError;
use crate::io::{read_json_optional, resolve_contained_path};

use super::dataset_types::{DatasetBucket, DatasetExample};

pub(super) fn rel_path(bucket: DatasetBucket, id: &str) -> PathBuf {
    Path::new("datasets")
        .join(bucket.as_str())
        .join(format!("{id}.json"))
}

pub(super) fn list_bucket(
    root: &Path,
    bucket: DatasetBucket,
) -> Result<Vec<DatasetExample>, LearningError> {
    let dir = resolve_contained_path(root, &Path::new("datasets").join(bucket.as_str()))?;

    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(LearningError::Storage(err.to_string())),
    };

    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json"))
        .collect();

    names.sort();

    let mut rows = Vec::new();

    for name in names {
        let rel = Path::new("datasets").join(bucket.as_str()).join(&name);

        if let Ok(Some(row)) = read_json_optional::<DatasetExample>(root, &rel) {
            rows.push(row);
        }
    }

    Ok(rows)
}

pub(super) fn write_json_immutable<T: Serialize>(
    root: &Path,
    rel: &Path,
    value: &T,
) -> Result<bool, LearningError> {
    let target = resolve_contained_path(root, rel)?;
    let parent = target
        .parent()
        .ok_or_else(|| LearningError::InvalidInput("missing dataset directory".into()))?;

    fs::create_dir_all(parent).map_err(|err| LearningError::Storage(err.to_string()))?;

    let bytes =
        serde_json::to_vec_pretty(value).map_err(|err| LearningError::Storage(err.to_string()))?;

    let mut temp =
        NamedTempFile::new_in(parent).map_err(|err| LearningError::Storage(err.to_string()))?;

    temp.write_all(&bytes)
        .map_err(|err| LearningError::Storage(err.to_string()))?;
    temp.write_all(b"\n")
        .map_err(|err| LearningError::Storage(err.to_string()))?;
    temp.as_file()
        .sync_all()
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    match temp.persist_noclobber(&target) {
        Ok(_) => Ok(true),
        Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(LearningError::Storage(err.error.to_string())),
    }
}
