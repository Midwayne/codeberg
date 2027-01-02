//! Which files an import names: relative paths, packages, crates and modules.

use super::providers::{canonical, Providers};
use super::{rust, Import};
use crate::index::graph::calls::Occurrence;
use crate::index::{Index, Source};
use crate::workspace::Repo;
use std::path::{Path, PathBuf};

/// One import key per language, whatever the file's extension spelling.
pub(super) fn language(path: &Path) -> Option<&'static str> {
    Some(match path.extension()?.to_str()? {
        "go" => "go",
        "py" | "pyi" => "py",
        "rs" => "rs",
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" => "js",
        "c" | "h" => "c",
        "java" => "java",
        "kt" | "kts" => "kt",
        "rb" | "rake" | "gemspec" => "rb",
        _ => return None,
    })
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut joined = path.as_os_str().to_owned();
    joined.push(suffix);
    PathBuf::from(joined)
}

/// Join a slash-separated import specifier onto `base` using OS separators so
/// Windows `\\?\` verbatim paths never contain literal `/`.
fn join_slash_path(base: &Path, spec: &str) -> PathBuf {
    let mut out = base.to_path_buf();

    for segment in spec.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            part => out.push(part),
        }
    }

    out
}

/// A JavaScript or TypeScript module: the exact file, its TypeScript source
/// when the import names emitted JavaScript, or an extensionless file or index.
fn js_file<'a>(index: &'a Index, candidate: &Path) -> Option<&'a Source> {
    let swaps: &[&str] = match candidate.extension().and_then(|ext| ext.to_str()) {
        Some("js") => &["ts", "tsx"],
        Some("jsx") => &["tsx"],
        Some("mjs") => &["mts"],
        Some("cjs") => &["cts"],
        _ => &[],
    };

    let exact = std::iter::once(candidate.to_path_buf());
    let swapped = swaps.iter().map(|ext| candidate.with_extension(ext));
    let suffixed = [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs"]
        .iter()
        .map(|suffix| with_suffix(candidate, suffix));
    let indexes = ["index.ts", "index.tsx", "index.js", "index.jsx"]
        .iter()
        .map(|name| candidate.join(name));

    exact
        .chain(swapped)
        .chain(suffixed)
        .chain(indexes)
        .find_map(|path| index.files.get(&path).map(AsRef::as_ref))
}

/// `pkg`, `pkg/sub/path`, `@scope/pkg` or `@scope/pkg/sub`.
fn package_name(module: &str) -> (&str, &str) {
    let split = if module.starts_with('@') { 2 } else { 1 };
    let cut = module
        .match_indices('/')
        .nth(split - 1)
        .map_or(module.len(), |(at, _)| at);

    (&module[..cut], module[cut..].trim_start_matches('/'))
}

/// `from .a import b` and `from .. import c`, relative to the importing file.
fn python_relative<'a>(index: &'a Index, file: &Path, import: &Import) -> Vec<(&'a Source, bool)> {
    let dots = import.module.len() - import.module.trim_start_matches('.').len();
    let mut dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    for _ in 1..dots {
        dir.pop();
    }

    let mut module = dir;
    for segment in import.module[dots..].split('.').filter(|s| !s.is_empty()) {
        module.push(segment);
    }

    let find = |base: &Path| {
        [with_suffix(base, ".py"), base.join("__init__.py")]
            .into_iter()
            .find_map(|path| index.files.get(&path).map(AsRef::as_ref))
    };

    let submodules = import
        .aliases
        .values()
        .filter_map(|name| find(&module.join(name)));
    submodules
        .map(|source| (source, true))
        .chain(find(&module).map(|source| (source, false)))
        .collect()
}

impl Import {
    pub(super) fn targets<'a>(
        &self,
        index: &'a Index,
        providers: &Providers<'a>,
        file: &Path,
        repo: &Repo,
        lang: &'static str,
    ) -> Vec<(&'a Source, bool)> {
        let relative = self.module.starts_with('.');
        let parent = file.parent().unwrap_or(file);

        let found: Vec<_> = match lang {
            "rs" => return rust::targets(index, self, file, &repo.root, &providers.crates),
            "py" if relative => return python_relative(index, file, self),
            "js" if relative => js_file(index, &canonical(&join_slash_path(parent, &self.module)))
                .into_iter()
                .collect(),
            "js" => {
                let (name, subpath) = package_name(&self.module);
                let packages = providers.packages.get(name).into_iter().flatten();

                packages
                    .filter_map(|package| {
                        js_file(
                            index,
                            &canonical(&join_slash_path(&package.root, &package.entry(subpath))),
                        )
                    })
                    .collect()
            }
            "c" | "rb" => {
                let path = canonical(&join_slash_path(parent, &self.module));
                let ruby = (lang == "rb").then(|| with_suffix(&path, ".rb"));

                std::iter::once(path)
                    .chain(ruby)
                    .find_map(|path| index.files.get(&path).map(AsRef::as_ref))
                    .into_iter()
                    .collect()
            }
            _ => providers.module(lang, &self.module),
        };

        prefer_local(found, &repo.key)
            .into_iter()
            .map(|source| (source, false))
            .collect()
    }

    pub(super) fn symbol<'a>(
        &'a self,
        usage: &Occurrence<'a>,
        lang: &str,
        whole: bool,
    ) -> Option<&'a str> {
        match self.namespace.as_deref() {
            Some(namespace) if usage.receiver != Some(namespace) => return None,
            None if lang == "js" && usage.receiver.is_some() => return None,
            _ => {}
        }

        if whole || self.aliases.is_empty() {
            Some(usage.name)
        } else {
            self.aliases.get(usage.name).map(String::as_str)
        }
    }
}

/// A module name several roots provide resolves to the importer's own root,
/// and a Python stub yields to the module it describes.
fn prefer_local<'a>(found: Vec<&'a Source>, repo: &str) -> Vec<&'a Source> {
    let in_repo = |source: &&Source| source.file.as_ref().is_some_and(|file| *file.repo == *repo);

    let mut kept: Vec<_> = if found.iter().any(in_repo) && found.len() > 1 {
        found.into_iter().filter(in_repo).collect()
    } else {
        found
    };

    let stub = |source: &&Source| {
        source
            .file
            .as_ref()
            .is_some_and(|file| file.path.extension().is_some_and(|ext| ext == "pyi"))
    };
    if kept.len() > 1 && kept.iter().any(|source| !stub(source)) {
        kept.retain(|source| !stub(source));
    }

    kept
}
