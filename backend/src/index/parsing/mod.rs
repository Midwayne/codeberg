//! Parse code and structured documents without assigning index IDs or embedding.

mod code;
mod headings;
mod sections;
#[cfg(test)]
mod tests;

pub(super) use code::{canonical_ext, language_name};

use super::{graph, Chunk, Kind};
use crate::workspace::Repo;
use std::ops::{Range, RangeInclusive};
use std::{collections::HashMap, io, path::Path, sync::Arc};
use tree_sitter::{Language, Parser};

/// Reuse one parser per extension during a scan.
#[derive(Default)]
pub(super) struct Parsers(HashMap<String, Parser>);

pub(super) struct Input<'a> {
    ext: &'a str,
    language: Option<Language>,
}

#[derive(Default)]
pub(super) struct Parsed {
    pub chunks: Vec<Chunk>,
    pub imports: graph::imports::Imports,
    pub file: Option<Chunk>,
    // Graph nodes for imported modules that may not resolve to a file.
    pub modules: Vec<Chunk>,
}

impl<'a> Input<'a> {
    pub fn for_path(path: &'a Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?;
        let language = code::language(ext);

        if language.is_none()
            && !matches!(
                ext,
                "markdown" | "md" | "json" | "toml" | "yaml" | "yml" | "txt"
            )
        {
            return None;
        }

        Some(Self { ext, language })
    }
}

impl Parsers {
    pub fn parse(
        &mut self,
        repo: &Repo,
        rel: &Path,
        input: Input<'_>,
        text: &Arc<str>,
        graph: bool,
    ) -> io::Result<Option<Parsed>> {
        let Input { ext, language } = input;
        let rel = crate::workspace::posix_path(rel);
        let data: &str = text;
        let source = Text {
            path: &rel,
            data,
            text,
            shared: (repo.key.as_str().into(), rel.as_path().into()),
            ext,
        };

        let Some(language) = language else {
            return Ok(Some(Parsed {
                chunks: sections::parse(&source),
                ..Parsed::default()
            }));
        };

        let parser = self.0.entry(ext.to_owned()).or_default();
        parser.set_language(&language).map_err(io::Error::other)?;

        let source = Text {
            ext: canonical_ext(ext),
            ..source
        };

        Ok(parser
            .parse(data, None)
            .map(|tree| code::collect(&source, tree.root_node(), graph)))
    }
}

struct Text<'a> {
    path: &'a Path,
    data: &'a str,
    // The same text, shared by every chunk of the file.
    text: &'a Arc<str>,
    // The repository key and path, shared by every chunk of the file.
    shared: (Arc<str>, Arc<Path>),
    ext: &'a str,
}

impl Text<'_> {
    fn chunk(
        &self,
        kind: Kind,
        symbol: &str,
        range: Range<usize>,
        lines: RangeInclusive<usize>,
    ) -> Chunk {
        Chunk {
            id: 0,
            repo: self.shared.0.clone(),
            path: self.shared.1.clone(),
            kind,
            symbol: symbol.into(),
            start_line: *lines.start(),
            end_line: *lines.end(),
            text: self.text.clone(),
            key: crate::embeddings::document_key(&self.data[range.clone()]),
            range,
            calls: Vec::new(),
            scope: Default::default(),
            uses: Vec::new(),
            parent: None,
            occurrence: 0,
        }
    }
}
