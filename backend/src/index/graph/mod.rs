//! Graph queries over definitions, imports, calls, and non-call references.
mod changes;
pub(super) mod imports;
pub(super) mod resolve;
pub(super) mod uses;
use crate::api::{number, string, Error, Result, INVALID, MISSING};
use crate::index::{Chunk, Index};
use crate::workspace::{self, Repo};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use tree_sitter::Node;

pub(super) fn call(node: Node, data: &str) -> Option<(String, usize, Option<String>)> {
    let mut target = match node.kind() {
        "call_expression" | "call" => node
            .child_by_field_name("function")
            .or_else(|| node.child_by_field_name("method"))
            .or_else(|| node.named_child(0))?,
        "new_expression" => node.child_by_field_name("constructor")?,
        "object_creation_expression" => node.child_by_field_name("type")?,
        "macro_invocation" => node.child_by_field_name("macro")?,
        "method_invocation" => node.child_by_field_name("name")?,
        _ => return None,
    };
    if target.kind() == "navigation_expression" {
        target = target.named_child(target.named_child_count().checked_sub(1)?)?;
        if target.kind() == "navigation_suffix" {
            target = target.named_child(0)?;
        }
    }
    while let Some(child) = target
        .child_by_field_name("field")
        .or_else(|| target.child_by_field_name("property"))
        .or_else(|| target.child_by_field_name("attribute"))
        .or_else(|| target.child_by_field_name("name"))
    {
        target = child;
    }
    if !target.kind().ends_with("identifier") {
        return None;
    }
    let prefix = &data[node.start_byte()..target.start_byte()];
    let receiver = prefix.trim_end().strip_suffix('.').map(|r| {
        r.rsplit(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
            .next()
            .unwrap_or("")
            .to_string()
    });
    Some((
        data[target.byte_range()].into(),
        node.start_position().row + 1,
        receiver,
    ))
}

struct Edge<'a> {
    kind: &'static str,
    src: &'a Chunk,
    dst: &'a Chunk,
    line: usize,
}

impl Edge<'_> {
    fn value(&self) -> Value {
        let (s, d) = (self.src, self.dst);
        json!({
        "src_repo":s.repo,"dst_repo":d.repo,"src":s.id,"dst":d.id,
        "kind":self.kind,"resolution":if s.repo!=d.repo{"import"}else{"textual"},"confidence":if s.repo!=d.repo{0.95}else if matches!(self.kind,"contains"|"defines"|"imports"){1.0}else if s.path==d.path{0.9}else{0.75},"line":self.line,
        "src_name":s.symbol,"dst_name":d.symbol,"src_path":s.path,"dst_path":d.path
        })
    }
}

struct Graph<'a> {
    nodes: Vec<&'a Chunk>,
    edges: Vec<Edge<'a>>,
}

impl Index {
    pub fn graph(&self, name: &str, a: &Value, repos: &[Repo]) -> Result<Value> {
        let key = string(a, "repo");
        let scoped = name == "get_architecture";
        if !key.is_empty() && !repos.iter().any(|r| r.key == key) {
            return Err(MISSING);
        }
        let nodes: Vec<_> = self
            .files
            .values()
            .flat_map(|f| f.chunks.iter().chain(f.file.iter()))
            .filter(|c| {
                !matches!(c.kind, "section" | "window" | "key")
                    && (!scoped || key.is_empty() || c.repo == key)
            })
            .collect();
        let mut graph = Graph::new(nodes);
        for source in self.files.values() {
            let Some(file) = &source.file else { continue };
            if scoped && !key.is_empty() && key != file.repo {
                continue;
            }

            for dst in source.chunks.iter().rev() {
                graph.edges.push(Edge {
                    src: file,
                    dst,
                    kind: "defines",
                    line: dst.start_line,
                });
                if let Some(i) = dst.parent {
                    graph.edges.push(Edge {
                        src: &source.chunks[i],
                        dst,
                        kind: "contains",
                        line: dst.start_line,
                    });
                }
            }
        }
        if !scoped {
            graph.link_imports(self, repos);
        }
        match name {
            "detect_changes" => graph.changes(a, repos),
            "get_architecture" => Ok(graph.architecture(
                a,
                if key.is_empty() && repos.len() == 1 {
                    &repos[0].key
                } else {
                    key
                },
            )),
            "trace_path" => graph.trace(a),
            "find_references" => graph.references(a, repos),
            _ => Err(MISSING),
        }
    }
}

impl<'a> Graph<'a> {
    fn new(nodes: Vec<&'a Chunk>) -> Self {
        let resolver = resolve::Resolver::new(&nodes);
        let mut edges = vec![];
        for &src in &nodes {
            for usage in &src.uses {
                if let Some(target) = resolver.resolve(src, &usage.name, None, usage.line) {
                    let (src, dst) = if usage.kind == "contains" {
                        (target, src)
                    } else {
                        (src, target)
                    };
                    if src.id != dst.id {
                        edges.push(Edge {
                            kind: usage.kind,
                            src,
                            dst,
                            line: usage.line,
                        });
                    }
                }
            }
            for (target, line, receiver) in &src.calls {
                if let Some(dst) = resolver.resolve(src, target, receiver.as_deref(), *line) {
                    edges.push(Edge {
                        kind: "calls",
                        src,
                        dst,
                        line: *line,
                    });
                }
            }
        }
        Self { nodes, edges }
    }

    fn trace(&self, a: &Value) -> Result<Value> {
        let kind = match string(a, "edge_kind") {
            "" => "calls",
            other => other,
        };
        if !matches!(
            kind,
            "contains" | "defines" | "calls" | "imports" | "inherits" | "references" | "all"
        ) {
            return Err(Error(501, "NOT_IMPLEMENTED"));
        }
        let direction = string(a, "direction");
        if !matches!(direction, "" | "both" | "in" | "out") {
            return Err(INVALID);
        }
        let mut frontier: HashSet<_> = self
            .nodes
            .iter()
            .filter(|n| {
                (string(a, "repo").is_empty() || n.repo == string(a, "repo"))
                    && n.symbol == string(a, "name")
                    && n.path.starts_with(string(a, "path_prefix"))
            })
            .map(|n| n.id)
            .collect();
        if frontier.len() > 1 {
            return Err(INVALID);
        }
        let mut seen = frontier.clone();
        let mut hops = vec![];
        for depth in 1..=number(a, "max_depth", 2).min(2) {
            let mut next = HashSet::new();
            for edge in self
                .edges
                .iter()
                .filter(|e| kind == "all" || kind == e.kind)
            {
                let (s, d) = (edge.src.id, edge.dst.id);
                let target = if direction != "in" && frontier.contains(&s) {
                    d
                } else if direction != "out" && frontier.contains(&d) {
                    s
                } else {
                    continue;
                };
                if !seen.insert(target) {
                    continue;
                }
                next.insert(target);
                let mut hop = edge.value();
                hop["depth"] = json!(depth);
                hops.push(hop);
                if hops.len() >= number(a, "limit", 64).min(256) {
                    return Ok(Value::Array(hops));
                }
            }
            frontier = next;
        }
        Ok(Value::Array(hops))
    }

    fn architecture(&self, a: &Value, repo: &str) -> Value {
        let mut degree = HashMap::new();
        for e in self.edges.iter().filter(|e| e.kind == "calls") {
            for id in [e.src.id, e.dst.id] {
                *degree.entry(id).or_insert(0usize) += 1;
            }
        }
        let mut languages = BTreeMap::new();
        let mut files = HashSet::new();
        let mut hubs = vec![];
        let mut entries = vec![];
        for &n in &self.nodes {
            if files.insert((&n.repo, &n.path)) {
                let ext = n.path.extension().unwrap().to_string_lossy();
                let lang = match ext.as_ref() {
                    "rs" => "rust",
                    "py" => "python",
                    "rb" => "ruby",
                    "ts" | "tsx" => "typescript",
                    "js" | "jsx" => "javascript",
                    "kt" => "kotlin",
                    other => other,
                };
                *languages.entry(lang.to_owned()).or_insert(0usize) += 1;
            }
            if n.kind == "file" {
                continue;
            }
            let d = degree.get(&n.id).copied().unwrap_or_default();
            let item =
                json!({"repo":n.repo,"name":n.symbol,"path":n.path,"kind":n.kind,"degree":d});
            if matches!(n.symbol.as_str(), "main" | "Main" | "ServeHTTP" | "Handler") {
                let mut entry = item.clone();
                entry["degree"] = json!(0);
                entries.push(entry)
            }
            if d > 0 {
                hubs.push(item)
            }
        }
        hubs.sort_by_key(|h| std::cmp::Reverse(h["degree"].as_u64()));
        hubs.truncate(number(a, "hub_limit", 10));
        let mut langs: Vec<_> = languages
            .into_iter()
            .map(|(lang, count)| json!({"lang":lang,"files":count}))
            .collect();
        langs.sort_by_key(|l| std::cmp::Reverse(l["files"].as_u64()));
        json!({"repo":repo,"nodes":self.nodes.len(),"refs":self.edges.iter().filter(|e|e.kind!="defines").count(),"languages":langs,"hubs":hubs,"entrypoints":entries})
    }

    fn references(&self, a: &Value, repos: &[Repo]) -> Result<Value> {
        let symbol = string(a, "symbol");
        if symbol.is_empty() {
            return Err(INVALID);
        }
        let limit = number(a, "limit", 50).min(200);
        let mut seen = HashSet::new();
        let mut graph = vec![];
        for edge in self
            .edges
            .iter()
            .filter(|e| {
                matches!(e.kind, "calls" | "references")
                    && (string(a, "repo").is_empty() || e.dst.repo == string(a, "repo"))
                    && e.dst.symbol == symbol
                    && e.dst.path.starts_with(string(a, "path_prefix"))
            })
            .take(limit)
        {
            seen.insert((edge.src.repo.clone(), edge.src.path.clone(), edge.line));
            graph.push(edge.value());
        }
        let mut matches = vec![];
        let mut full = graph.len() >= limit;
        for repo in repos
            .iter()
            .filter(|r| string(a, "repo").is_empty() || r.key == string(a, "repo"))
        {
            if full {
                break;
            }
            let opts = json!({"repo":repo.key,"pattern":format!(r"\b{}\b",regex::escape(symbol)),"limit":limit,"path_glob":string(a,"path_glob")});
            let hits = workspace::run(repos, "grep", &opts)?;
            for hit in hits.as_array().unwrap() {
                if !seen.insert((
                    repo.key.clone(),
                    PathBuf::from(string(hit, "path")),
                    number(hit, "line", 0),
                )) {
                    continue;
                }
                matches.push(hit.clone());
                if graph.len() + matches.len() >= limit {
                    full = true;
                    break;
                }
            }
        }
        let source = if graph.is_empty() {
            "grep"
        } else if matches.is_empty() {
            "graph"
        } else {
            "graph+grep"
        };
        Ok(
            json!({"graph":graph,"matches":matches,"partial":true,"limit_reached":full,"source":source}),
        )
    }
}

#[cfg(test)]
mod quality_tests;
