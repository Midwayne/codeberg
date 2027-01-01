//! Error type and relative path containment validation for `ContextStore`.

use std::fs;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;

/// Errors produced by dynamic-context storage or bounded reading.
#[derive(Debug, Error)]
pub enum ContextError {
    #[error("invalid context path: {0}")]
    InvalidPath(String),

    #[error("context path not found or not allowed: {0}")]
    PathDenied(String),

    #[error("context file is unreadable or too large: {0}")]
    Unreadable(String),

    #[error("context I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl ContextError {
    /// Stable error code surfaced to callers and tools.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidPath(_) => "invalid_context_path",
            Self::PathDenied(_) => "context_path_denied",
            Self::Unreadable(_) => "context_file_unreadable",
            Self::Io(_) => "context_io_error",
        }
    }
}

/// Validate a relative path contains no traversal, NUL, or absolute prefix.
pub(super) fn safe_rel(rel: &str) -> Result<PathBuf, ContextError> {
    if rel.is_empty() || rel.contains('\0') {
        return Err(ContextError::InvalidPath(rel.to_owned()));
    }

    if rel.starts_with('/') || rel.starts_with('\\') || Path::new(rel).is_absolute() {
        return Err(ContextError::InvalidPath(rel.to_owned()));
    }

    let mut clean = PathBuf::new();

    for raw in rel.split(['/', '\\']) {
        if raw.is_empty() || raw == "." {
            continue;
        }

        if raw == ".." {
            return Err(ContextError::InvalidPath(rel.to_owned()));
        }

        let mut comps = Path::new(raw).components();

        match comps.next() {
            Some(Component::Normal(part)) if comps.next().is_none() => clean.push(part),
            _ => return Err(ContextError::InvalidPath(rel.to_owned())),
        }
    }

    if clean.as_os_str().is_empty() {
        return Err(ContextError::InvalidPath(rel.to_owned()));
    }

    Ok(clean)
}

/// Create parent directories and verify canonical containment inside `root`.
pub(super) fn prepare_write_path(root: &Path, rel: &str) -> Result<PathBuf, ContextError> {
    let safe = safe_rel(rel)?;
    let abs = root.join(&safe);
    let parent = abs
        .parent()
        .ok_or_else(|| ContextError::InvalidPath(rel.to_owned()))?;

    fs::create_dir_all(parent)?;

    let real_root = fs::canonicalize(root)?;
    let real_parent = fs::canonicalize(parent)?;

    if !real_parent.starts_with(&real_root) {
        return Err(ContextError::PathDenied(rel.to_owned()));
    }

    let file_name = abs
        .file_name()
        .ok_or_else(|| ContextError::InvalidPath(rel.to_owned()))?;
    let candidate = real_parent.join(file_name);

    // Reject pre-existing symlinks pointing outside the context root.
    if let Ok(meta) = fs::symlink_metadata(&candidate) {
        if meta.file_type().is_symlink() {
            let target = fs::canonicalize(&candidate)
                .map_err(|_| ContextError::PathDenied(rel.to_owned()))?;

            if !target.starts_with(&real_root) {
                return Err(ContextError::PathDenied(rel.to_owned()));
            }
        }
    }

    Ok(candidate)
}
