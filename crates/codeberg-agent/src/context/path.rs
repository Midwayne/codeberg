//! Error type and relative path containment validation for `ContextStore`.

use std::fs;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;

use super::safe_io::is_symlink_or_reparse;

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

/// Create parent directories segment-by-segment without following symlinks and verify containment.
pub(super) fn prepare_write_path(root: &Path, rel: &str) -> Result<PathBuf, ContextError> {
    let safe = safe_rel(rel)?;

    let root_meta = fs::symlink_metadata(root)?;

    if is_symlink_or_reparse(&root_meta) || !root_meta.is_dir() {
        return Err(ContextError::PathDenied(rel.to_owned()));
    }

    let real_root = fs::canonicalize(root)?;
    let components: Vec<_> = safe.components().collect();
    let Some((file_comp, parent_comps)) = components.split_last() else {
        return Err(ContextError::InvalidPath(rel.to_owned()));
    };

    let mut cur = real_root.clone();

    for comp in parent_comps {
        cur.push(comp.as_os_str());

        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if is_symlink_or_reparse(&meta) || !meta.is_dir() {
                    return Err(ContextError::PathDenied(rel.to_owned()));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => match fs::create_dir(&cur) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let meta = fs::symlink_metadata(&cur)?;

                    if is_symlink_or_reparse(&meta) || !meta.is_dir() {
                        return Err(ContextError::PathDenied(rel.to_owned()));
                    }
                }
                Err(e) => return Err(ContextError::Io(e)),
            },
            Err(err) => return Err(ContextError::Io(err)),
        }
    }

    let real_parent = fs::canonicalize(&cur)?;

    if !real_parent.starts_with(&real_root) {
        return Err(ContextError::PathDenied(rel.to_owned()));
    }

    let candidate = real_parent.join(file_comp.as_os_str());

    // Reject any pre-existing symlink or Windows reparse point unconditionally on write.
    if let Ok(meta) = fs::symlink_metadata(&candidate) {
        if is_symlink_or_reparse(&meta) {
            return Err(ContextError::PathDenied(rel.to_owned()));
        }
    }

    Ok(candidate)
}
