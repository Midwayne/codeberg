use crate::workspace::{self, Repo};
use std::path::Path;

fn marker(path: &Path) -> bool {
    [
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
    ]
    .iter()
    .any(|m| path.join(m).exists())
        || path.read_dir().is_ok_and(|mut dir| {
            dir.any(|e| e.is_ok_and(|v| v.path().extension().is_some_and(|ext| ext == "gemspec")))
        })
}

pub(super) fn discover(root: &Path) -> Vec<Repo> {
    let key = root
        .file_name()
        .unwrap_or(root.as_os_str())
        .to_string_lossy()
        .into_owned();
    let mut roots = vec![Repo {
        key,
        root: root.into(),
    }];
    if marker(root) {
        return roots;
    }
    for entry in workspace::walk(root, &[], Some(3)).flatten().skip(1) {
        let path = entry.path();
        let rel = path.strip_prefix(root).unwrap();
        if !path.is_dir()
            || rel
                .components()
                .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
            || roots.iter().skip(1).any(|r| path.starts_with(&r.root))
            || !marker(path)
        {
            continue;
        }
        let mut key = entry.file_name().to_string_lossy().into_owned();
        let fallback = rel.to_string_lossy().replace('/', "-");
        if roots.iter().any(|r| r.key == key) {
            key = fallback.clone()
        }
        let mut i = 2;
        while roots.iter().any(|r| r.key == key) {
            key = format!("{fallback}-{i}");
            i += 1;
        }
        roots.push(Repo {
            key,
            root: path.into(),
        });
        if roots.len() > 200 {
            break;
        }
    }
    roots
}
