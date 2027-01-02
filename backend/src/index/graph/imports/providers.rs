//! Where non-relative imports point: Go modules, Python and JVM packages,
//! npm package names and Cargo crate names declared by the configured roots.

use super::literal;
use crate::index::{Index, Source};
use crate::workspace::{self, Repo};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

fn read_manifest(root: &Path, name: &str) -> Option<String> {
    let canonical_root = root.canonicalize().ok()?;
    let path = root.join(name).canonicalize().ok()?;

    if !path.starts_with(&canonical_root) {
        return None;
    }

    workspace::read(&path).ok()
}

pub(super) fn canonical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();

    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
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

/// An npm package: its root and the manifest that maps entry points.
pub(super) struct Package {
    pub root: PathBuf,
    pub manifest: Value,
}

impl Package {
    /// The entry for `subpath` ("" for the package itself), relative to the root.
    pub(super) fn entry(&self, subpath: &str) -> String {
        let key = if subpath.is_empty() {
            ".".to_owned()
        } else {
            format!("./{subpath}")
        };

        let exported = self.manifest.get("exports").and_then(|exports| {
            let entry = match exports {
                Value::Object(map) if map.keys().any(|k| k.starts_with('.')) => map.get(&key)?,
                other if subpath.is_empty() => other,
                _ => return None,
            };

            entry.as_str().or_else(|| {
                ["import", "require", "default"]
                    .iter()
                    .find_map(|condition| entry[*condition].as_str())
            })
        });

        let main = || {
            self.manifest["module"]
                .as_str()
                .or_else(|| self.manifest["main"].as_str())
                .unwrap_or("index")
        };

        match exported {
            Some(entry) => entry.to_owned(),
            None if subpath.is_empty() => main().to_owned(),
            None => subpath.to_owned(),
        }
    }
}

pub(super) struct Providers<'a> {
    modules: HashMap<(&'static str, String), Vec<&'a Source>>,
    pub packages: HashMap<String, Vec<Package>>,
    // Ambiguous crate names are dropped.
    pub crates: HashMap<String, PathBuf>,
}

impl<'a> Providers<'a> {
    pub(super) fn new(index: &'a Index, repos: &[Repo]) -> Self {
        let mut providers = Self {
            modules: HashMap::new(),
            packages: HashMap::new(),
            crates: HashMap::new(),
        };
        let mut duplicate = Vec::new();

        for repo in repos {
            providers.read_manifests(repo, &mut duplicate);
        }

        for name in duplicate {
            providers.crates.remove(&name);
        }

        providers.index_sources(index, repos);
        providers
    }

    fn read_manifests(&mut self, repo: &Repo, duplicate: &mut Vec<String>) {
        let root = &repo.root;

        if let Some(name) = read_manifest(root, "Cargo.toml")
            .as_deref()
            .and_then(crate_name)
        {
            let name = name.replace('-', "_");
            if self.crates.insert(name.clone(), root.join("src")).is_some() {
                duplicate.push(name);
            }
        }

        let manifest = read_manifest(root, "package.json")
            .and_then(|data| serde_json::from_str::<Value>(&data).ok());
        if let Some(manifest) = manifest {
            if let Some(name) = manifest["name"].as_str().map(str::to_owned) {
                let package = Package {
                    root: root.clone(),
                    manifest,
                };
                self.packages.entry(name).or_default().push(package);
            }
        }
    }

    fn index_sources(&mut self, index: &'a Index, repos: &[Repo]) {
        let go: Vec<_> = repos
            .iter()
            .filter_map(|repo| {
                let data = read_manifest(&repo.root, "go.mod")?;
                let module = data
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("module "))?;
                Some((module.trim().to_owned(), repo.root.clone()))
            })
            .collect();

        for (path, source) in &index.files {
            let Some(file) = &source.file else { continue };
            let mut add =
                |lang, module: String| self.modules.entry((lang, module)).or_default().push(source);

            match super::targets::language(&file.path) {
                Some("py") => {
                    let module = file
                        .path
                        .with_extension("")
                        .to_string_lossy()
                        .replace('/', ".");
                    add("py", module.trim_end_matches(".__init__").to_owned());
                }
                Some(lang @ ("java" | "kt")) if !source.imports.package.is_empty() => {
                    for chunk in &source.chunks {
                        add(lang, format!("{}.{}", source.imports.package, chunk.symbol));
                    }
                }
                Some("go") => {
                    for (module, root) in go.iter().filter(|(_, root)| path.starts_with(root)) {
                        let Some(dir) = path.parent().and_then(|d| d.strip_prefix(root).ok())
                        else {
                            continue;
                        };

                        let dir = workspace::posix_path(dir);
                        let key = match dir.to_str() {
                            Some("") => module.clone(),
                            _ => format!("{module}/{}", dir.display()),
                        };
                        add("go", key);
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn module(&self, lang: &'static str, module: &str) -> Vec<&'a Source> {
        self.modules
            .get(&(lang, module.to_owned()))
            .cloned()
            .unwrap_or_default()
    }
}
