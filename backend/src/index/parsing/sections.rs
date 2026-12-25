use crate::index::Chunk;
use crate::workspace::Repo;
use std::path::Path;
use std::sync::Arc;
use tree_sitter::Parser;

pub fn parse(repo: &Repo, path: &Path, data: &str, ext: &str) -> Vec<Chunk> {
    let mut output = Sections {
        data,
        repo,
        path,
        chunks: vec![],
    };
    match ext {
        "md" | "markdown" => output.split("section", ext),
        "yaml" | "yml" | "toml" => output.split("key", ext),
        "json" => output.json(),
        _ => {}
    }
    if output.chunks.is_empty() || (!matches!(ext, "md" | "markdown") && output.chunks.len() > 256)
    {
        output.chunks.clear();
        output.emit("window", "", 0..data.len(), 1);
    }
    output.chunks
}

struct Sections<'a> {
    data: &'a str,
    repo: &'a Repo,
    path: &'a Path,
    chunks: Vec<Chunk>,
}

impl Sections<'_> {
    fn emit(
        &mut self,
        kind: &'static str,
        symbol: &str,
        range: std::ops::Range<usize>,
        mut line: usize,
    ) {
        let size = if kind == "window" { 50 } else { 200 };
        let mut remaining = &self.data[range.clone()];
        while !remaining.is_empty() {
            let n = remaining
                .split_inclusive('\n')
                .take(size)
                .map(str::len)
                .sum::<usize>();
            let (part, tail) = remaining.split_at(n);
            let count = part.lines().count();
            let start = range.end - remaining.len();
            self.chunks.push(Chunk {
                id: 0,
                repo: self.repo.key.clone(),
                path: self.path.into(),
                kind,
                symbol: symbol.into(),
                start_line: line,
                end_line: line + count - 1,
                range: start..start + part.len(),
                body: part.into(),
                vector: Arc::default(),
                calls: vec![],
                scope: Default::default(),
                uses: vec![],
                parent: None,
                occurrence: 0,
            });
            remaining = tail;
            line += count;
        }
    }

    fn split(&mut self, kind: &'static str, ext: &str) {
        let data = self.data;
        let mut headings = Headings::default();
        let mut symbol = String::new();
        let (mut start, mut offset, mut first) = (0, 0, 1);
        for (i, line) in data.split_inclusive('\n').enumerate() {
            let next = match ext {
                "md" | "markdown" => headings.next(line.trim_end()),
                "toml" => table(line),
                _ => yaml(line),
            };
            if let Some(name) = next {
                if !data[start..offset].trim().is_empty() {
                    self.emit(kind, &symbol, start..offset, first);
                }
                symbol = name;
                first = i + 1;
                start = offset;
            }
            offset += line.len();
        }
        if !data[start..].trim().is_empty() {
            self.emit(kind, &symbol, start..data.len(), first)
        }
    }

    fn json(&mut self) {
        let data = self.data;
        let mut parser = Parser::new();
        if parser
            .set_language(&tree_sitter_json::LANGUAGE.into())
            .is_err()
        {
            return;
        }
        let Some(tree) = parser.parse(data, None) else {
            return;
        };
        let root = tree.root_node();
        let Some(object) = root
            .named_child(0)
            .filter(|n| n.kind() == "object" && !n.has_error() && n.named_child_count() <= 256)
        else {
            return;
        };
        let mut cursor = object.walk();
        for pair in object.named_children(&mut cursor) {
            let Some(key) = pair.child_by_field_name("key") else {
                continue;
            };
            let Ok(name) = serde_json::from_str::<String>(&data[key.byte_range()]) else {
                continue;
            };
            self.emit(
                "key",
                &name,
                pair.byte_range(),
                pair.start_position().row + 1,
            );
        }

        // Keep a valid leading object searchable even during an unfinished edit.
        let tail = &data[object.end_byte()..];
        if !tail.trim().is_empty() {
            self.emit(
                "key",
                "",
                object.end_byte()..data.len(),
                object.end_position().row + 1,
            );
        }
    }
}

fn table(line: &str) -> Option<String> {
    let text = line.split('#').next()?.trim();
    let key = text
        .strip_prefix("[[")
        .and_then(|s| s.strip_suffix("]]"))
        .or_else(|| text.strip_prefix('[')?.strip_suffix(']'))?;
    Some(key.trim().into())
}

fn yaml(line: &str) -> Option<String> {
    if line.starts_with([' ', '\t', '#', '-']) {
        return None;
    }
    let (at, _) = line.match_indices(':').find(|(at, _)| {
        let rest = &line[at + 1..];
        rest.is_empty() || rest.starts_with(char::is_whitespace)
    })?;
    let raw = line[..at].trim();
    if !raw.starts_with(['\'', '"']) && raw.contains(['{', '[']) {
        return None;
    }
    let key = raw.trim_matches(['\'', '"']);
    (!key.is_empty()).then(|| key.into())
}

#[derive(Default)]
struct Headings {
    fence: Option<(char, usize)>,
    stack: Vec<(usize, String)>,
}

impl Headings {
    fn next(&mut self, line: &str) -> Option<String> {
        let trimmed = line.trim_start_matches(' ');
        if line.len() - trimmed.len() > 3 {
            return None;
        }
        let marker = trimmed.chars().next()?;
        let n = trimmed.chars().take_while(|&c| c == marker).count();
        if let Some((open, width)) = self.fence {
            if marker == open && n >= width && trimmed[n..].trim().is_empty() {
                self.fence = None
            }
            return None;
        }
        if matches!(marker, '`' | '~') && n >= 3 {
            self.fence = Some((marker, n));
            return None;
        }
        if marker != '#' || n > 6 {
            return None;
        }
        let rest = &trimmed[n..];
        if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
            return None;
        }
        let bare = rest.trim_end_matches('#');
        let title = if bare.ends_with(char::is_whitespace) {
            bare
        } else {
            rest
        }
        .trim();
        self.stack.retain(|(depth, _)| *depth < n);
        self.stack.push((n, title.to_owned()));
        Some(
            self.stack
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join(" > "),
        )
    }
}
