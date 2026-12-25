use super::literal;
use crate::index::{Index, Source};
use crate::workspace::{self, Repo};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn read_manifest(root: &Path, name: &str) -> Option<String> {
    let path = root.join(name).canonicalize().ok()?;

    if !path.starts_with(root) {
        return None;
    }

    workspace::read(&path).ok()
}

fn js_entry(manifest: &Value) -> Option<&str> {
    if let Some(exports) = manifest.get("exports") {
        let root = exports.get(".").unwrap_or(exports);
        return root.as_str().or_else(|| {
            ["import", "require", "default"]
                .iter()
                .find_map(|key| root[*key].as_str())
        });
    }

    Some(
        manifest["module"]
            .as_str()
            .or_else(|| manifest["main"].as_str())
            .unwrap_or("index.js"),
    )
}

pub(super) fn canonical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();

    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }

    out
}

fn crate_name(manifest: &str) -> Option<&str> {
    let mut package = false;

    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            package = line == "[package]";
        }

        if package
            && line
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "name")
        {
            return literal(line);
        }
    }

    None
}

fn js_package(root: &Path) -> Option<(String, PathBuf)> {
    let data = read_manifest(root, "package.json")?;
    let manifest: Value = serde_json::from_str(&data).ok()?;
    let name = manifest["name"].as_str()?;
    let path = canonical(&root.join(js_entry(&manifest)?));

    path.starts_with(root).then(|| (name.to_owned(), path))
}

fn providers(repos: &[Repo]) -> HashMap<(&'static str, String), Option<PathBuf>> {
    let mut map = HashMap::new();

    // Duplicate providers leave the module ambiguous.
    let mut add = |lang, name: &str, path: PathBuf| {
        map.entry((lang, name.into()))
            .and_modify(|v| *v = None)
            .or_insert(Some(path));
    };

    for repo in repos {
        let root = &repo.root;

        if let Some(data) = read_manifest(root, "go.mod") {
            if let Some(module) = data.lines().find_map(|l| l.trim().strip_prefix("module ")) {
                add("go", module.trim(), root.clone());
            }
        }

        if let Some(data) = read_manifest(root, "Cargo.toml") {
            if let Some(name) = crate_name(&data) {
                add("rs", &name.replace('-', "_"), root.join("src/lib.rs"));
            }
        }

        if let Some((name, path)) = js_package(root) {
            add("js", &name, path);
        }
    }

    map
}

pub(super) type Targets<'a> = HashMap<(&'a str, String), Vec<&'a Source>>;

pub(super) fn destinations<'a>(index: &'a Index, repos: &[Repo]) -> Targets<'a> {
    let mut targets = Targets::new();
    let manifest = providers(repos);

    for (path, source) in &index.files {
        let Some(file) = &source.file else { continue };
        let Some(ext) = file.path.extension().and_then(|ext| ext.to_str()) else {
            continue;
        };

        let mut add =
            |lang: &'a str, module: String| targets.entry((lang, module)).or_default().push(source);

        match ext {
            "py" => {
                let module = file
                    .path
                    .with_extension("")
                    .to_string_lossy()
                    .replace('/', ".");
                add(ext, module.trim_end_matches(".__init__").to_owned());
            }
            "java" | "kt" if !source.imports.package.is_empty() => {
                for c in &source.chunks {
                    add(ext, format!("{}.{}", source.imports.package, c.symbol));
                }
            }
            _ => {}
        }

        for ((lang, name), entry) in &manifest {
            let Some(entry) = entry else { continue };
            if *lang == "go" && ext == "go" && path.starts_with(entry) {
                let Some(sub) = path.parent().and_then(|dir| dir.strip_prefix(entry).ok()) else {
                    continue;
                };

                add(
                    "go",
                    if sub.as_os_str().is_empty() {
                        name.clone()
                    } else {
                        format!("{name}/{}", sub.display())
                    },
                );
            } else if entry == path {
                add(lang, name.clone());
            }
        }
    }

    targets
}
