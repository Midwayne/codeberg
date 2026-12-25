//! Rust `use` items: the module path, the names brought into scope, and the
//! files those modules live in (`a.rs`, `a/mod.rs`, a crate's `lib.rs`).

use super::Import;
use crate::index::{Index, Source};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tree_sitter::Node;

/// `use crate::a::{b, c as d};` and `pub use self::x::Y;` alike.
pub(super) fn parse(node: Node, data: &str) -> Option<Import> {
    let argument = node.child_by_field_name("argument")?;
    let text = data[argument.byte_range()]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let (module, aliases) = split(&text)?;

    Some(Import {
        module,
        line: node.start_position().row + 1,
        aliases,
        namespace: None,
    })
}

fn split(text: &str) -> Option<(String, HashMap<String, String>)> {
    if let Some((module, list)) = text.split_once("::{") {
        let names = list.strip_suffix('}')?;
        let simple = super::aliases(names, " as ")
            .into_iter()
            .filter(|(alias, name)| !name.contains(['{', ':']) && !alias.contains(['{', ':']))
            .collect();

        return Some((module.to_owned(), simple));
    }

    if let Some(module) = text.strip_suffix("::*") {
        return Some((module.to_owned(), HashMap::new()));
    }

    let (path, alias) = text.split_once(" as ").unwrap_or((text, ""));
    let Some((module, name)) = path.rsplit_once("::") else {
        return Some((path.to_owned(), HashMap::new()));
    };

    let alias = if alias.is_empty() { name } else { alias };
    Some((
        module.to_owned(),
        HashMap::from([(alias.to_owned(), name.to_owned())]),
    ))
}

/// The directory holding the submodules of the module `file` defines.
fn module_dir(file: &Path) -> Option<PathBuf> {
    let parent = file.parent()?;

    match file.file_name()?.to_str()? {
        "mod.rs" | "lib.rs" | "main.rs" => Some(parent.to_owned()),
        _ => Some(parent.join(file.file_stem()?)),
    }
}

fn module_file<'a>(index: &'a Index, dir: &Path) -> Option<&'a Source> {
    let mut named = dir.as_os_str().to_owned();
    named.push(".rs");

    [
        PathBuf::from(named),
        dir.join("mod.rs"),
        dir.join("lib.rs"),
        dir.join("main.rs"),
    ]
    .iter()
    .find_map(|path| index.files.get(path).map(AsRef::as_ref))
}

/// The `src` directory of the crate holding `file`.
fn crate_root(file: &Path, repo: &Path) -> PathBuf {
    file.ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(repo))
        .find(|dir| dir.join("Cargo.toml").is_file())
        .unwrap_or(repo)
        .join("src")
}

fn resolve_dir(
    module: &str,
    file: &Path,
    repo: &Path,
    crates: &HashMap<String, PathBuf>,
) -> Option<PathBuf> {
    let mut segments = module.split("::").filter(|s| !s.is_empty());

    let mut dir = match segments.next()? {
        "crate" => crate_root(file, repo),
        "self" => module_dir(file)?,
        "super" => module_dir(file)?.parent()?.to_owned(),
        name => crates.get(name)?.clone(),
    };

    for segment in segments {
        match segment {
            "super" => {
                dir.pop();
            }
            "self" => {}
            name => dir.push(name),
        }
    }

    Some(dir)
}

/// Files an import names, with `true` when a whole module was imported
/// (`use crate::util;`) rather than items from it.
pub(super) fn targets<'a>(
    index: &'a Index,
    import: &Import,
    file: &Path,
    repo: &Path,
    crates: &HashMap<String, PathBuf>,
) -> Vec<(&'a Source, bool)> {
    let Some(dir) = resolve_dir(&import.module, file, repo, crates) else {
        return Vec::new();
    };

    let modules = import
        .aliases
        .values()
        .filter_map(|name| module_file(index, &dir.join(name)))
        .map(|source| (source, true));

    modules
        .chain(module_file(index, &dir).map(|source| (source, false)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_items_split_into_module_and_names() {
        let (module, names) = split("crate::a::{b, c as d}").unwrap();
        assert_eq!(module, "crate::a");
        assert_eq!(names["d"], "c");

        let (module, names) = split("crate::a::b").unwrap();
        assert_eq!((module.as_str(), names["b"].as_str()), ("crate::a", "b"));

        assert!(split("super::x::*").unwrap().1.is_empty());
    }
}
