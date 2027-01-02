//! Cursor/VS Code compatible `mcp.json` document parser.

use std::path::Path;

use serde_json::{Map, Value};

use crate::config_server::{parse_server, ParsedServer};
use crate::types::{McpInterpolateContext, McpServerConfig};

/// Output of parsing one `mcp.json` document.
#[derive(Debug, Clone, Default)]
pub struct ParsedMcpJson {
    pub servers: Vec<McpServerConfig>,
    pub suppressed: Vec<String>,
    pub warnings: Vec<String>,
}

/// Callback used to read optional files referenced by `mcp.json` (such as `envFile`).
pub type FileReader<'a> = &'a dyn Fn(&Path) -> Option<String>;

/// Optional context for resolving `envFile` entries inside `mcp.json`.
#[derive(Clone, Default)]
pub struct ParseMcpJsonOptions<'a> {
    pub config_dir: Option<&'a Path>,
    pub read_file: Option<FileReader<'a>>,
}

/// Parses a Cursor-compatible MCP JSON document (`mcpServers` or VS Code `servers`).
///
/// Invalid documents yield warnings and an empty server list rather than returning an error.
pub fn parse_mcp_json(
    text: &str,
    ctx: &McpInterpolateContext,
    opts: &ParseMcpJsonOptions<'_>,
) -> ParsedMcpJson {
    let mut warnings = Vec::new();
    let parsed: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(err) => {
            return ParsedMcpJson {
                servers: Vec::new(),
                suppressed: Vec::new(),
                warnings: vec![format!("invalid JSON ({err})")],
            };
        }
    };

    let Some(root) = parsed.as_object() else {
        return ParsedMcpJson {
            servers: Vec::new(),
            suppressed: Vec::new(),
            warnings: vec!["MCP config root must be a JSON object".to_string()],
        };
    };

    // VS Code `servers` first, Cursor `mcpServers` last so `mcpServers` wins on collision.
    let mut entries = Map::new();

    if let Some(alias) = root.get("servers").and_then(Value::as_object) {
        for (name, raw) in alias {
            entries.insert(name.clone(), raw.clone());
        }
    }

    if let Some(native) = root.get("mcpServers").and_then(Value::as_object) {
        for (name, raw) in native {
            entries.insert(name.clone(), raw.clone());
        }
    }

    let mut servers = Vec::new();
    let mut suppressed = Vec::new();

    for (name, raw) in &entries {
        match parse_server(name, raw, ctx, opts, &mut warnings) {
            ParsedServer::Enabled(server) => servers.push(server),
            ParsedServer::Suppressed => suppressed.push(name.clone()),
            ParsedServer::Invalid => {}
        }
    }

    ParsedMcpJson {
        servers,
        suppressed,
        warnings,
    }
}
