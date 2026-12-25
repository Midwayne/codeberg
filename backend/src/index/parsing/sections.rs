use super::headings::{table, yaml, Headings};
use super::Text;
use crate::index::Chunk;
use std::cell::RefCell;
use tree_sitter::Parser;

thread_local! {
    // One JSON parser per indexing thread, reused for every document.
    static JSON: RefCell<Parser> = RefCell::new(json_parser());
}

/// Without the grammar, `parse` returns `None` and no keys are emitted.
fn json_parser() -> Parser {
    let mut parser = Parser::new();
    let _ = parser.set_language(&tree_sitter_json::LANGUAGE.into());

    parser
}

pub(super) fn parse(source: &Text) -> Vec<Chunk> {
    let mut output = Sections {
        source,
        chunks: Vec::new(),
    };
    let ext = source.ext;

    match ext {
        "md" | "markdown" => output.split("section"),
        "yaml" | "yml" | "toml" => output.split("key"),
        "json" => output.json(),
        _ => {}
    }

    if output.chunks.is_empty() || (!matches!(ext, "md" | "markdown") && output.chunks.len() > 256)
    {
        output.chunks.clear();
        output.emit("window", "", 0..source.data.len(), 1);
    }

    output.chunks
}

struct Sections<'a> {
    source: &'a Text<'a>,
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
        let mut remaining = &self.source.data[range.clone()];

        while !remaining.is_empty() {
            let n = remaining
                .split_inclusive('\n')
                .take(size)
                .map(str::len)
                .sum::<usize>();
            let (part, tail) = remaining.split_at(n);
            let count = part.lines().count();
            let start = range.end - remaining.len();

            let chunk = self.source.chunk(
                kind,
                symbol,
                start..start + part.len(),
                line..=line + count - 1,
            );
            self.chunks.push(chunk);

            remaining = tail;
            line += count;
        }
    }

    fn split(&mut self, kind: &'static str) {
        let data = self.source.data;
        let mut headings = Headings::default();
        let mut symbol = String::new();
        let (mut start, mut offset, mut first) = (0, 0, 1);

        for (i, line) in data.split_inclusive('\n').enumerate() {
            let next = match self.source.ext {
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
            self.emit(kind, &symbol, start..data.len(), first);
        }
    }

    fn json(&mut self) {
        let data = self.source.data;

        let Some(tree) = JSON.with_borrow_mut(|parser| parser.parse(data, None)) else {
            return;
        };

        let root = tree.root_node();
        let Some(object) = root
            .named_child(0)
            .filter(|n| n.kind() == "object" && n.named_child_count() <= 256)
            .filter(|n| tolerable(*n, data))
        else {
            return;
        };

        let mut cursor = object.walk();
        let pairs: Vec<_> = object
            .named_children(&mut cursor)
            .filter(|n| n.kind() == "pair")
            .collect();

        for pair in pairs {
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

/// JSONC files such as `tsconfig.json` have comments and trailing commas.
/// Recovery leaves every pair intact, so only other syntax errors fall back
/// to fixed windows.
fn tolerable(object: tree_sitter::Node, data: &str) -> bool {
    let mut cursor = object.walk();
    let children: Vec<_> = object.named_children(&mut cursor).collect();

    children.iter().all(|child| match child.kind() {
        "pair" | "comment" => true,
        "ERROR" => data[child.byte_range()].trim().chars().all(|c| c == ','),
        _ => false,
    })
}
