//! Map tool paths onto a repository without letting them leave its root.

use crate::api::{Result, FORBIDDEN, MISSING};
use std::path::{Component, Path, PathBuf};

/// Normalize a repo-relative path lexically. `..` is allowed while it stays
/// inside the root, so `src/../lib.rs` names `lib.rs`.
pub(crate) fn relative(path: &str) -> Result<PathBuf> {
    let mut clean = PathBuf::new();

    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir if clean.pop() => {}
            _ => return Err(escape(path)),
        }
    }

    Ok(clean)
}

/// Normalize relative repository paths to POSIX `/` separators on every OS.
pub(crate) fn posix_path(path: &Path) -> PathBuf {
    let mut parts = Vec::new();

    for component in path.components() {
        if let Component::Normal(part) = component {
            parts.push(part.to_string_lossy().replace('\\', "/"));
        }
    }

    PathBuf::from(parts.join("/"))
}

/// Resolve an existing path, following symlinks only while they stay inside root.
pub(crate) fn existing(root: &Path, path: &str) -> Result<PathBuf> {
    let full = root.join(relative(path)?);

    let real = full.canonicalize().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => missing(path),
        _ => error.into(),
    })?;

    if !real.starts_with(root) {
        return Err(escape(path));
    }

    Ok(real)
}

pub(crate) fn missing(path: &str) -> crate::api::Error {
    MISSING.with(format!("not found: {}", display(path)))
}

fn escape(path: &str) -> crate::api::Error {
    FORBIDDEN.with(format!("path escapes repo root: {}", display(path)))
}

fn display(path: &str) -> &str {
    if path.is_empty() {
        "."
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_components_are_allowed_until_they_leave_the_root() {
        assert_eq!(relative("src/../lib.rs").unwrap(), Path::new("lib.rs"));
        assert_eq!(relative("./a/./b").unwrap(), Path::new("a/b"));

        for path in ["..", "../x", "a/../../x", "/etc/passwd"] {
            assert_eq!(relative(path).unwrap_err().status(), 403, "{path}");
        }
    }
}
