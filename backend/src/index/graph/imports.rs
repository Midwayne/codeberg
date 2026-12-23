use super::{Edge, Graph};
use crate::index::{Index, Source};
use crate::workspace::{self, Repo};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tree_sitter::Node;

#[derive(Default, Clone)]
pub(in crate::index) struct Imports {
    package: String,
    entries: Vec<Import>,
}

#[derive(Clone)]
struct Import {
    module: String,
    line: usize,
    aliases: HashMap<String, String>,
    namespace: Option<String>,
}

fn literal(text: &str) -> Option<&str> {
    let start = text.find(['\'', '"', '`'])?;
    let rest = &text[start + 1..];
    Some(&rest[..rest.find(text.as_bytes()[start] as char)?])
}

impl Imports {
    pub(in crate::index) fn observe(&mut self, node: Node, data: &str, ext: &str) {
        let text = &data[node.byte_range()];
        let line = node.start_position().row + 1;
        let mut aliases = HashMap::new();
        let module = match node.kind() {
            "package_declaration" | "package_header" | "package_clause" => {
                self.package = text
                    .trim_start_matches("package")
                    .trim()
                    .trim_end_matches(';')
                    .into();
                return;
            }
            "import_spec" | "preproc_include" => literal(text),
            "import_statement" if matches!(ext, "js" | "jsx" | "ts" | "tsx" | "mjs") => {
                let bindings = text
                    .split_once('{')
                    .and_then(|(_, rest)| rest.split_once('}'));
                if let Some((names, _)) = bindings {
                    for item in names.split(',') {
                        let (name, alias) = item
                            .trim()
                            .split_once(" as ")
                            .unwrap_or((item.trim(), item.trim()));
                        aliases.insert(alias.into(), name.into());
                    }
                }
                literal(text)
            }
            "import_from_statement" => {
                let Some((module, names)) = text.trim_start_matches("from ").split_once(" import ")
                else {
                    return;
                };
                for item in names.split(',') {
                    let (name, alias) = item
                        .trim()
                        .split_once(" as ")
                        .unwrap_or((item.trim(), item.trim()));
                    aliases.insert(alias.into(), name.into());
                }
                Some(module)
            }
            "import_declaration" | "import" | "import_header"
                if matches!(ext, "kt" | "kts" | "java") =>
            {
                Some(text.trim_start_matches("import ").trim_end_matches(';'))
            }
            "use_declaration" => text
                .trim_start_matches("use ")
                .split_once("::")
                .map(|(name, _)| name),
            "call" if ext == "rb" && text.starts_with("require_relative ") => literal(text),
            _ => None,
        };
        if let Some(module) = module {
            self.entries.push(Import {
                namespace: match ext {
                    "go" => Some(
                        node.child_by_field_name("name")
                            .map(|n| &data[n.byte_range()])
                            .unwrap_or_else(|| module.rsplit('/').next().unwrap_or(module))
                            .into(),
                    ),
                    "ts" | "tsx" | "js" | "jsx" => text
                        .split_once("* as ")
                        .and_then(|(_, r)| r.split_whitespace().next())
                        .map(String::from),
                    _ => None,
                },
                module: module.to_owned(),
                line,
                aliases,
            });
        }
    }
}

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

fn canonical(path: &Path) -> PathBuf {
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

fn providers(repos: &[Repo]) -> HashMap<(&'static str, String), Option<PathBuf>> {
    let mut map = HashMap::new();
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
            let mut package = false;
            for line in data.lines().map(str::trim) {
                if line.starts_with('[') {
                    package = line == "[package]"
                }
                if package
                    && line
                        .split_once('=')
                        .is_some_and(|(key, _)| key.trim() == "name")
                {
                    if let Some(name) = literal(line) {
                        add("rs", &name.replace('-', "_"), root.join("src/lib.rs"))
                    }
                    break;
                }
            }
        }
        if let Some(manifest) =
            read_manifest(root, "package.json").and_then(|s| serde_json::from_str::<Value>(&s).ok())
        {
            if let (Some(name), Some(entry)) = (manifest["name"].as_str(), js_entry(&manifest)) {
                let path = canonical(&root.join(entry));
                if path.starts_with(root) {
                    add("js", name, path)
                }
            }
        }
    }
    map
}

type Targets<'a> = HashMap<(&'a str, String), Vec<&'a Source>>;

fn destinations<'a>(index: &'a Index, repos: &[Repo]) -> Targets<'a> {
    let mut targets = Targets::new();
    let manifest = providers(repos);
    for (path, source) in &index.files {
        let Some(file) = &source.file else { continue };
        let ext = file.path.extension().unwrap().to_str().unwrap();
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
                let sub = path.parent().unwrap().strip_prefix(entry).unwrap();
                add(
                    "go",
                    if sub.as_os_str().is_empty() {
                        name.clone()
                    } else {
                        format!("{name}/{}", sub.display())
                    },
                );
            } else if entry == path {
                add(lang, name.clone())
            }
        }
    }
    targets
}

impl<'a> Graph<'a> {
    pub(super) fn link_imports(&mut self, index: &'a Index, repos: &[Repo]) {
        let providers = destinations(index, repos);
        let local: HashSet<_> = self
            .edges
            .iter()
            .filter(|e| e.src.path == e.dst.path && e.src.repo == e.dst.repo)
            .map(|e| (e.src.id, e.kind, e.line, e.dst.symbol.as_str()))
            .collect();
        let mut calls: HashMap<_, Vec<_>> = HashMap::new();
        let mut imports = HashSet::new();
        for (path, source) in &index.files {
            let Some(file) = &source.file else { continue };
            let ext = file.path.extension().unwrap().to_str().unwrap();
            for import in &source.imports.entries {
                let lang = match ext {
                    "ts" | "tsx" | "jsx" | "mjs" => "js",
                    other => other,
                };
                let targets = if import.module.starts_with('.') || matches!(ext, "c" | "h" | "rb") {
                    let candidate = canonical(&path.parent().unwrap().join(&import.module));
                    let suffixes: &[&str] = match lang {
                        "js" => &[".ts", ".js", ".tsx", "/index.ts", "/index.js"],
                        "rb" => &[".rb"],
                        _ => &[],
                    };
                    let target = index
                        .files
                        .get(&candidate)
                        .or_else(|| {
                            if lang == "js" && candidate.extension().is_some_and(|s| s == "js") {
                                index.files.get(&candidate.with_extension("ts"))
                            } else {
                                None
                            }
                        })
                        .or_else(|| {
                            suffixes.iter().find_map(|ext| {
                                index
                                    .files
                                    .get(Path::new(&format!("{}{ext}", candidate.display())))
                            })
                        });
                    target.map(|src| vec![src.as_ref()]).unwrap_or_default()
                } else {
                    providers
                        .get(&(lang, import.module.clone()))
                        .cloned()
                        .unwrap_or_default()
                };
                for target in targets {
                    let Some(dst_file) = &target.file else {
                        continue;
                    };
                    if !imports.insert((file.id, dst_file.id, import.line)) {
                        continue;
                    }
                    self.edges.push(Edge {
                        kind: "imports",
                        src: file,
                        dst: dst_file,
                        line: import.line,
                    });
                    for caller in &source.chunks {
                        let sites = caller
                            .calls
                            .iter()
                            .map(|(name, line, receiver)| {
                                (name, *line, receiver.as_deref(), "calls")
                            })
                            .chain(
                                caller
                                    .uses
                                    .iter()
                                    .filter(|u| u.kind == "references")
                                    .map(|u| (&u.name, u.line, None, "references")),
                            );
                        for (name, line, receiver, kind) in sites {
                            if let Some(namespace) = &import.namespace {
                                if receiver != Some(namespace.as_str()) {
                                    continue;
                                }
                            } else if receiver.is_some() && lang == "js" {
                                continue;
                            }
                            if caller.scope.shadowed(receiver.unwrap_or(name)) {
                                continue;
                            }
                            if local.contains(&(caller.id, kind, line, name.as_str())) {
                                continue;
                            }
                            let symbol = import.aliases.get(name).unwrap_or(name);
                            if !import.aliases.is_empty() && !import.aliases.contains_key(name) {
                                continue;
                            }
                            for dst in target.chunks.iter().filter(|c| c.symbol == *symbol) {
                                calls
                                    .entry((caller.id, line, name, kind))
                                    .or_default()
                                    .push((caller, dst));
                            }
                        }
                    }
                }
            }
        }
        self.edges.retain(|e| {
            !calls
                .get(&(e.src.id, e.line, &e.dst.symbol, e.kind))
                .is_some_and(|v| v.len() == 1)
        });
        let mut ordered = calls.into_iter().collect::<Vec<_>>();
        ordered.sort_unstable_by_key(|(key, _)| *key);
        for ((_, line, _, kind), pairs) in ordered {
            if let [(src, dst)] = pairs.as_slice() {
                self.edges.push(Edge {
                    kind,
                    src,
                    dst,
                    line,
                });
            }
        }
    }
}
