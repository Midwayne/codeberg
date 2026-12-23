mod ann;
mod graph;
mod search;
mod sections;
use super::*;
use sha2::{Digest, Sha256};
use std::path::Path;
use tree_sitter::{Language, Node, Parser};

#[derive(Default, Clone)]
pub struct Index {
    pub stopped: Arc<std::sync::Mutex<bool>>,
    files: std::collections::BTreeMap<PathBuf, Arc<Source>>,
    next_id: u64,
    neighbors: Option<Arc<ann::Neighbors>>,
    pub worker: Option<Arc<std::sync::Mutex<worker::Worker>>>,
}

#[derive(Clone)]
struct Source {
    stamp: std::time::SystemTime,
    digest: [u8; 32],
    size: u64,
    imports: graph::imports::Imports,
    file: Option<Chunk>,
    chunks: Vec<Chunk>,
}

#[derive(Serialize, Clone)]
struct Chunk {
    id: u64,
    repo: String,
    path: PathBuf,
    symbol: String,
    kind: &'static str,
    start_line: usize,
    end_line: usize,
    #[serde(skip)]
    body: String,
    #[serde(skip)]
    vector: Arc<[f32]>,
    #[serde(skip)]
    calls: Vec<(String, usize, Option<String>)>,
    #[serde(skip)]
    scope: graph::resolve::Scope,
    #[serde(skip)]
    uses: Vec<graph::uses::Usage>,
    #[serde(skip)]
    parent: Option<usize>,
    #[serde(skip)]
    occurrence: usize,
}

impl Index {
    pub fn refresh(&self, repos: &[Repo]) -> std::io::Result<Self> {
        self.refresh_changed(repos, &Default::default())
    }

    pub fn refresh_changed(
        &self,
        repos: &[Repo],
        changes: &watch::Changes,
    ) -> std::io::Result<Self> {
        let mut next = Self {
            stopped: self.stopped.clone(),
            next_id: self.next_id,
            worker: self.worker.clone(),
            ..Default::default()
        };
        let max_bytes = std::env::var("CBERG_MAX_FILE_BYTES")
            .ok()
            .filter(|v| !v.is_empty())
            .map_or(Ok(1_048_576), |v| v.parse::<u64>())
            .map_err(std::io::Error::other)?;
        let graph = graph_enabled();
        let mut parsers = HashMap::new();
        for repo in repos {
            for entry in files::walk(&repo.root, repos, None).flatten() {
                let path = entry.path();
                let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
                    continue;
                };
                let language = language(ext);
                let code = language.is_some();
                if language.is_none()
                    && !matches!(
                        ext,
                        "markdown" | "md" | "json" | "toml" | "yaml" | "yml" | "txt"
                    )
                {
                    continue;
                };
                let Ok(meta) = entry.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                let stamp = meta.modified()?;
                let size = meta.len();
                if max_bytes > 0 && size > max_bytes {
                    continue;
                }
                if let Some(old) = self
                    .files
                    .get(path)
                    .filter(|f| f.stamp == stamp && f.size == size && !changes.includes(path))
                {
                    next.files.insert(path.into(), old.clone());
                    continue;
                }
                let Ok(data) = std::fs::read_to_string(path) else {
                    continue;
                };
                // The watcher can report a real edit even when size and mtime
                // match. Reuse unchanged chunks on duplicate notifications.
                let digest: [u8; 32] = Sha256::digest(data.as_bytes()).into();
                if let Some(old) = self
                    .files
                    .get(path)
                    .filter(|f| f.digest == digest && f.stamp == stamp)
                {
                    next.files.insert(path.into(), old.clone());
                    continue;
                }
                let rel = path.strip_prefix(&repo.root).unwrap();
                let mut imports = graph::imports::Imports::default();
                let mut top_level = Vec::new();
                let mut chunks = if let Some(language) = language {
                    let parser = parsers.entry(ext.to_owned()).or_insert_with(Parser::new);
                    parser
                        .set_language(&language)
                        .map_err(std::io::Error::other)?;
                    let Some(tree) = parser.parse(&data, None) else {
                        continue;
                    };
                    let mut chunks = Vec::new();
                    collect(
                        &mut chunks,
                        repo,
                        rel,
                        &data,
                        tree.root_node(),
                        &mut imports,
                        (&mut top_level, graph),
                    );
                    chunks
                } else {
                    sections::parse(repo, rel, &data, ext)
                };
                let mut occurrences = HashMap::new();
                for chunk in &mut chunks {
                    let count = occurrences
                        .entry((chunk.kind, chunk.symbol.clone()))
                        .or_insert(0);
                    chunk.occurrence = *count;
                    *count += 1;
                    next.next_id += 1;
                    chunk.id = next.next_id;
                    if let Some(worker) = &self.worker {
                        chunk.vector = worker.lock().unwrap().document(&chunk.body)?;
                    }
                }
                let file = if code {
                    next.next_id += 1;
                    Some(Chunk {
                        id: next.next_id,
                        repo: repo.key.clone(),
                        path: rel.into(),
                        symbol: rel.file_name().unwrap().to_string_lossy().into_owned(),
                        kind: "file",
                        start_line: 0,
                        end_line: 0,
                        body: String::new(),
                        vector: Arc::default(),
                        calls: vec![],
                        scope: Default::default(),
                        uses: top_level,
                        parent: None,
                        occurrence: 0,
                    })
                } else {
                    None
                };
                next.files.insert(
                    path.into(),
                    Arc::new(Source {
                        imports,
                        file,
                        stamp,
                        digest,
                        size,
                        chunks,
                    }),
                );
            }
        }
        if let Some(worker) = &self.worker {
            let _permit = self.stopped.lock().unwrap();
            if *_permit {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let unchanged = self.next_id == next.next_id
                && self.files.len() == next.files.len()
                && self.files.iter().all(|(path, source)| {
                    next.files.get(path).is_some_and(|f| Arc::ptr_eq(f, source))
                });
            next.neighbors = if unchanged && self.neighbors.is_some() {
                self.neighbors.clone()
            } else {
                let dim = worker.lock().unwrap().dimension();
                ann::Neighbors::build(&next, repos, dim)?
            };
            worker.lock().unwrap().cache.save()?;
        }
        Ok(next)
    }

    pub(super) fn embed_initial(
        mut self,
        repos: &[Repo],
        config: WorkerConfig,
    ) -> std::io::Result<Self> {
        let mut worker = worker::Worker::start(config)?;
        worker.prefill(
            self.files
                .values()
                .flat_map(|f| f.chunks.iter().map(|c| c.body.as_str())),
            &self.stopped,
        )?;
        for source in self.files.values_mut() {
            if *self.stopped.lock().unwrap() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            for chunk in &mut Arc::make_mut(source).chunks {
                chunk.vector = worker.document(&chunk.body)?;
            }
        }
        let _permit = self.stopped.lock().unwrap();
        if *_permit {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        self.neighbors = ann::Neighbors::build(&self, repos, worker.dimension())?;
        worker.cache.save()?;
        drop(_permit);
        self.worker = Some(Arc::new(std::sync::Mutex::new(worker)));
        Ok(self)
    }

    pub fn count(&self, key: &str) -> usize {
        self.files
            .values()
            .flat_map(|f| &f.chunks)
            .filter(|c| c.repo == key)
            .count()
    }

    pub fn query(&self, name: &str, a: &Value) -> Result<Value> {
        let repo = string(a, "repo");
        let symbol = string(a, "name");
        let kind = string(a, "kind");
        let needle = symbol.to_ascii_lowercase();
        let limit = if name == "file_outline" {
            256
        } else {
            number(a, "limit", 20).min(64)
        };
        let mut hits = Vec::new();
        for c in self.files.values().flat_map(|f| {
            f.file
                .iter()
                .filter(|_| name == "search_graph" && kind != "symbol")
                .chain(&f.chunks)
        }) {
            if !repo.is_empty() && c.repo != repo {
                continue;
            }
            if !kind.is_empty() && kind != c.kind && !(name == "search_graph" && kind == "symbol") {
                continue;
            }
            match name {
                "get_chunk" if a["id"] == c.id => {
                    let mut value = c.hit();
                    value.as_object_mut().unwrap().remove("score");
                    value["body"] = json!(c.body);
                    value["truncated"] = json!(false);
                    return Ok(value);
                }
                "file_outline" if c.path == Path::new(string(a, "path")) => hits.push(c.hit()),
                "find_symbol"
                    if !needle.is_empty() && c.symbol.to_ascii_lowercase().contains(&needle) =>
                {
                    hits.push(c.hit())
                }
                "search_graph"
                    if !matches!(c.kind, "section" | "key" | "window")
                        && c.symbol == symbol
                        && c.path.starts_with(string(a, "path_prefix")) =>
                {
                    hits.push(c.graph_node())
                }
                _ => {}
            }
            if hits.len() >= limit {
                break;
            }
        }
        if name == "get_chunk" || (name == "file_outline" && hits.is_empty()) {
            return Err(MISSING);
        }
        Ok(Value::Array(hits))
    }
}

impl Chunk {
    fn graph_node(&self) -> Value {
        let mut v = json!(self);
        v.as_object_mut().unwrap().remove("symbol");
        v["name"] = json!(self.symbol);
        let kind = match self.kind {
            "function" => 1,
            "method" => 2,
            "class" => 3,
            "struct" => 4,
            "interface" => 5,
            _ => 0,
        };
        v["qname"] = if self.kind == "file" {
            json!(self.path)
        } else {
            json!(format!(
                "{}::{kind}::{}#{}",
                self.path.display(),
                self.symbol,
                self.occurrence
            ))
        };
        v
    }

    fn hit(&self) -> Value {
        let mut v = json!(self);
        v["score"] = json!(1.0);
        v["snippet"] = json!(self.body.chars().take(256).collect::<String>());
        v
    }
}

fn language(ext: &str) -> Option<Language> {
    Some(
        match ext {
            "go" => tree_sitter_go::LANGUAGE,
            "py" => tree_sitter_python::LANGUAGE,
            "rs" => tree_sitter_rust::LANGUAGE,
            "js" | "jsx" | "mjs" | "cjs" => tree_sitter_javascript::LANGUAGE,
            "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
            "tsx" => tree_sitter_typescript::LANGUAGE_TSX,
            "c" | "h" => tree_sitter_c::LANGUAGE,
            "java" => tree_sitter_java::LANGUAGE,
            "rb" => tree_sitter_ruby::LANGUAGE,
            "kt" | "kts" => tree_sitter_kotlin_ng::LANGUAGE,
            _ => return None,
        }
        .into(),
    )
}

fn definition(node: Node<'_>) -> Option<(&'static str, Node<'_>)> {
    let kind = match node.kind() {
        "function_definition"
        | "function_declaration"
        | "function_item"
        | "generator_function_declaration" => "function",
        "method"
        | "singleton_method"
        | "method_definition"
        | "method_declaration"
        | "constructor_declaration" => "method",
        "class_declaration" | "class_definition" | "class" | "enum_item" => "class",
        "struct_item" | "struct_specifier" => "struct",
        "trait_item" | "interface_declaration" => "interface",
        "type_spec" => match node.child_by_field_name("type")?.kind() {
            "struct_type" => "struct",
            "interface_type" => "interface",
            _ => return None,
        },
        "variable_declarator"
            if matches!(
                node.child_by_field_name("value")?.kind(),
                "arrow_function" | "function_expression"
            ) =>
        {
            "function"
        }
        _ => return None,
    };
    let mut name = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("declarator"))
        .or_else(|| {
            let mut cursor = node.walk();
            let found = node
                .named_children(&mut cursor)
                .find(|n| n.kind() == "identifier");
            found
        })?;
    while let Some(child) = name.child_by_field_name("declarator") {
        name = child
    }
    Some((kind, name))
}

fn collect(
    chunks: &mut Vec<Chunk>,
    repo: &Repo,
    path: &Path,
    data: &str,
    root: Node,
    imports: &mut graph::imports::Imports,
    (top_level, graph): (&mut Vec<graph::uses::Usage>, bool),
) {
    let ext = path.extension().unwrap().to_str().unwrap();
    let mut cursor = root.walk();
    let mut scopes = vec![];
    loop {
        let node = cursor.node();
        if graph {
            imports.observe(node, data, ext)
        }
        while scopes
            .last()
            .is_some_and(|&(end, _)| node.start_byte() >= end)
        {
            scopes.pop();
        }
        if let Some((_, parent)) = scopes.last().copied().filter(|_| graph) {
            let owner: &mut Chunk = &mut chunks[parent];
            owner.scope.observe(node, data, ext);
            if let Some(usage) = graph::uses::usage(node, data, ext) {
                let owner: &mut Chunk = &mut chunks[parent];
                owner.uses.push(usage);
            }
            if let Some(call) = graph::call(node, data) {
                let owner: &mut Chunk = &mut chunks[parent];
                owner.calls.push(call);
            }
        }
        if graph
            && scopes.is_empty()
            && node.parent().is_some_and(|p| {
                p.kind() == "variable_declarator" && p.child_by_field_name("value") == Some(node)
            })
        {
            if let Some(usage) = graph::uses::usage(node, data, ext) {
                top_level.push(usage)
            }
        }
        if let Some((kind, name)) = definition(node) {
            let parent = scopes.last().map(|&(_, index)| index);
            scopes.push((node.end_byte(), chunks.len()));
            chunks.push(Chunk {
                id: 0,
                repo: repo.key.clone(),
                path: path.into(),
                symbol: data[name.byte_range()].into(),
                kind,
                start_line: node.start_position().row + 1,
                end_line: node.end_position().row + 1,
                body: data[node.byte_range()].into(),
                vector: Arc::default(),
                calls: vec![],
                scope: graph::resolve::Scope::new(node, data, parent.map(|i| &chunks[i])),
                uses: graph::uses::owner(node, data).into_iter().collect(),
                parent,
                occurrence: 0,
            });
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

pub(crate) fn backend_name() -> &'static str {
    ann::remote::backend()
}

/// Emit the same spans used by search without starting HTTP, a watcher or a model.
pub fn export_chunks(key: String, path: PathBuf) -> std::io::Result<()> {
    use std::io::Write;
    let repo = Repo {
        key,
        root: path.canonicalize()?,
    };
    if !repo.root.is_dir() {
        return Err(std::io::ErrorKind::NotADirectory.into());
    }
    let index = Index::default().refresh(&[repo])?;
    let mut output = std::io::stdout().lock();
    for file in index.files.values() {
        for c in &file.chunks {
            let row = json!({"id":format!("{}:{}:{}:{}",c.repo,c.path.display(),c.start_line,c.symbol),
                "repo":c.repo,"path":c.path,"symbol":c.symbol,"kind":c.kind,
                "line":c.start_line,"end_line":c.end_line,"text":c.body});
            serde_json::to_writer(&mut output, &row)?;
            writeln!(output)?;
        }
    }
    Ok(())
}

pub(super) fn clear_remote(repos: &[Repo]) -> std::io::Result<()> {
    ann::remote::clear(repos)
}

pub(super) fn graph_enabled() -> bool {
    !matches!(
        std::env::var("CBERG_GRAPH")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "0" | "off" | "false" | "no"
    )
}
