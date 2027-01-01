//! Markdown-with-JSON-frontmatter parsing, serialization, and atomic writes for Knowledge files.

use std::fs;
use std::io::Write;
use std::path::{Component, Path};

use serde_json::{Map, Value};
use tempfile::NamedTempFile;

use crate::error::LearningError;
use crate::io::resolve_contained_path;
use crate::knowledge::types::KnowledgeArtifact;

/// Validates a lowercase-kebab-case artifact slug safe for use as a `.md` filename stem.
pub fn validate_slug(slug: &str) -> Result<(), LearningError> {
    let valid = !slug.is_empty()
        && slug.len() <= 120
        && slug
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(is_slug_byte));

    if valid {
        Ok(())
    } else {
        Err(LearningError::InvalidInput(format!(
            "invalid knowledge slug '{slug}': expected lowercase-kebab-case"
        )))
    }
}

/// Parses a Markdown artifact formatted as `---\n<JSON metadata>\n---\n<body>`.
pub fn parse_artifact(raw: &str) -> Result<KnowledgeArtifact, LearningError> {
    let rest = raw
        .strip_prefix("---\n")
        .ok_or_else(|| LearningError::Storage("missing knowledge frontmatter delimiter".into()))?;

    let (meta_json, body) = rest
        .split_once("\n---\n")
        .ok_or_else(|| LearningError::Storage("unterminated knowledge frontmatter".into()))?;

    let mut meta: Map<String, Value> = serde_json::from_str(meta_json)
        .map_err(|err| LearningError::Storage(format!("invalid knowledge metadata JSON: {err}")))?;

    meta.insert("body".to_owned(), Value::String(body.trim().to_owned()));

    serde_json::from_value::<KnowledgeArtifact>(Value::Object(meta))
        .map_err(|err| LearningError::Storage(format!("invalid knowledge artifact fields: {err}")))
}

/// Serializes a Knowledge artifact into `---\n<pretty JSON metadata>\n---\n\n<body>\n`.
pub fn serialize_artifact(artifact: &KnowledgeArtifact) -> Result<String, LearningError> {
    let value = serde_json::to_value(artifact)
        .map_err(|err| LearningError::Storage(format!("failed to serialize artifact: {err}")))?;

    let mut meta = match value {
        Value::Object(map) => map,
        _ => {
            return Err(LearningError::Storage(
                "knowledge artifact metadata must serialize to an object".into(),
            ))
        }
    };

    meta.remove("body");

    let meta_json = serde_json::to_string_pretty(&meta)
        .map_err(|err| LearningError::Storage(format!("failed to format metadata: {err}")))?;

    Ok(format!(
        "---\n{meta_json}\n---\n\n{}\n",
        artifact.body.trim()
    ))
}

/// Atomically writes UTF-8 text beneath `root/rel`, creating parent directories without symlinks.
pub fn write_text_atomic(root: &Path, rel: &Path, content: &str) -> Result<(), LearningError> {
    let target = resolve_contained_path(root, rel)?;
    let parent = ensure_parent_dir(root, &target)?;

    let mut temp =
        NamedTempFile::new_in(&parent).map_err(|err| LearningError::Storage(err.to_string()))?;

    temp.write_all(content.as_bytes())
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    temp.as_file()
        .sync_all()
        .map_err(|err| LearningError::Storage(err.to_string()))?;

    temp.persist(&target)
        .map_err(|err| LearningError::Storage(err.error.to_string()))?;

    Ok(())
}

/// Reads optional UTF-8 text beneath `root/rel`, rejecting symlinks and traversal.
pub fn read_text_optional(root: &Path, rel: &Path) -> Result<Option<String>, LearningError> {
    let target = resolve_contained_path(root, rel)?;

    match fs::read_to_string(&target) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(LearningError::Storage(err.to_string())),
    }
}

fn ensure_parent_dir(root: &Path, target: &Path) -> Result<std::path::PathBuf, LearningError> {
    let parent = target
        .parent()
        .ok_or_else(|| LearningError::InvalidInput("missing parent directory".into()))?;

    let rel_parent = parent
        .strip_prefix(root)
        .map_err(|_| LearningError::InvalidInput("path escapes learning root".into()))?;

    let mut current = root.to_path_buf();
    fs::create_dir_all(&current).map_err(|err| LearningError::Storage(err.to_string()))?;

    for component in rel_parent.components() {
        if let Component::Normal(part) = component {
            current.push(part);

            if let Ok(meta) = fs::symlink_metadata(&current) {
                if meta.file_type().is_symlink() {
                    return Err(LearningError::InvalidInput(
                        "symlinks are not allowed inside the learning directory".into(),
                    ));
                }
            } else {
                fs::create_dir(&current).map_err(|err| LearningError::Storage(err.to_string()))?;
            }
        }
    }

    Ok(current)
}

fn is_slug_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}
