//! Find the repositories inside a project directory.

use crate::workspace::{skip_dir, Repo};
use std::path::{Path, PathBuf};

const DEPTH: usize = 3;
const MAX_FOUND: usize = 200;

/// Version control or the manifests cross-repository import linking reads.
const MARKERS: [&str; 13] = [
    ".git",
    "go.mod",
    "package.json",
    "Cargo.toml",
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "Gemfile",
    "CMakeLists.txt",
    "meson.build",
];

fn marker(path: &Path) -> bool {
    MARKERS
        .iter()
        .any(|name| path.join(name).symlink_metadata().is_ok())
        || path.read_dir().is_ok_and(|mut dir| {
            dir.any(|e| e.is_ok_and(|v| v.path().extension().is_some_and(|ext| ext == "gemspec")))
        })
}

/// The project directory first, then each repository below it with a unique key.
/// `key` keeps the key tools and saved knowledge already use for the directory.
pub(super) fn discover(root: &Path, key: Option<&str>) -> Vec<Repo> {
    let name = root
        .file_name()
        .unwrap_or(root.as_os_str())
        .to_string_lossy();
    let mut roots = vec![Repo {
        key: key.map_or_else(|| name.into_owned(), str::to_owned),
        root: root.into(),
    }];

    if marker(root) {
        return roots;
    }

    let mut found = Vec::new();
    scan(root, 1, &mut found);
    found.sort();

    for path in found {
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let key = unique_key(&roots, relative);

        roots.push(Repo { key, root: path });
    }

    roots
}

fn scan(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = dir.read_dir() else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let name = entry.file_name();
        let directory = entry.file_type().is_ok_and(|kind| kind.is_dir());

        if !directory || name.to_string_lossy().starts_with('.') || skip_dir(&name) {
            continue;
        }

        if found.len() >= MAX_FOUND {
            return;
        }

        let path = entry.path();
        if marker(&path) {
            found.push(path);
        } else if depth < DEPTH {
            scan(&path, depth + 1, found);
        }
    }
}

fn unique_key(roots: &[Repo], relative: &Path) -> String {
    let used = |key: &str| roots.iter().any(|repo| repo.key == key);
    let name = relative.file_name().unwrap_or_default().to_string_lossy();

    if !used(&name) {
        return name.into_owned();
    }

    let fallback = relative.to_string_lossy().replace(['/', '\\'], "-");
    let mut key = fallback.clone();
    let mut suffix = 2;

    while used(&key) {
        key = format!("{fallback}-{suffix}");
        suffix += 1;
    }

    key
}
