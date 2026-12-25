//! Parse code and structured documents without assigning index IDs or embedding.
mod code;
mod sections;

use super::{graph, Chunk};
use crate::workspace::Repo;
use std::{collections::HashMap, io, path::Path, sync::Arc};
use tree_sitter::{Language, Parser};

/// Reuse one parser per extension during a scan.
#[derive(Default)]
pub(super) struct Parsers(HashMap<String, Parser>);

pub(super) struct Input<'a> {
    ext: &'a str,
    language: Option<Language>,
}

pub(super) struct Parsed {
    pub chunks: Vec<Chunk>,
    pub imports: graph::imports::Imports,
    pub file: Option<Chunk>,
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
        data: &str,
        graph: bool,
    ) -> io::Result<Option<Parsed>> {
        let Input { ext, language } = input;
        let code = language.is_some();
        let mut imports = graph::imports::Imports::default();
        let mut top_level = Vec::new();
        let chunks = if let Some(language) = language {
            let parser = self.0.entry(ext.to_owned()).or_default();
            parser
                .set_language(&language)
                .map_err(std::io::Error::other)?;
            let Some(tree) = parser.parse(data, None) else {
                return Ok(None);
            };
            let mut chunks = Vec::new();
            code::collect(
                &mut chunks,
                repo,
                rel,
                data,
                tree.root_node(),
                &mut imports,
                (&mut top_level, graph),
            );
            chunks
        } else {
            sections::parse(repo, rel, data, ext)
        };
        let file = if code {
            Some(Chunk {
                id: 0,
                repo: repo.key.clone(),
                path: rel.into(),
                symbol: rel.file_name().unwrap().to_string_lossy().into_owned(),
                kind: "file",
                start_line: 0,
                end_line: 0,
                range: 0..0,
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

        Ok(Some(Parsed {
            chunks,
            imports,
            file,
        }))
    }
}
