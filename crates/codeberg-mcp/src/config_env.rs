//! Transport kind inference, `.env` file parsing, and `mcp-disabled.json` parsing helpers.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::config_parse::FileReader;
use crate::config_values::{interpolate_map, interpolate_mcp_string, value_as_string};
use crate::types::{McpInterpolateContext, McpTransportKind};

/// Normalizes transport `type` strings from `mcp.json`.
pub fn normalize_kind(kind: &str) -> Option<McpTransportKind> {
    let normalized = kind.trim().to_ascii_lowercase().replace('_', "-");

    match normalized.as_str() {
        "stdio" | "stdio-transport" => Some(McpTransportKind::Stdio),
        "http" | "streamable-http" | "streamablehttp" => Some(McpTransportKind::Http),
        "sse" | "server-sent-events" => Some(McpTransportKind::Sse),
        _ => None,
    }
}

/// Infers `http` vs `sse` from a remote MCP URL matching `inferUrlKind` in `config/values.ts`.
pub fn infer_url_kind(url: &str) -> McpTransportKind {
    let without_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path_and_query = without_scheme
        .find('/')
        .map_or("", |idx| &without_scheme[idx..]);
    let path_only = path_and_query
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');

    if path_only.eq_ignore_ascii_case("/sse")
        || path_only.len() >= 4
            && path_only.as_bytes()[path_only.len() - 4..].eq_ignore_ascii_case(b"/sse")
    {
        return McpTransportKind::Sse;
    }

    let lower = url.to_ascii_lowercase();

    for segment in lower.split('/') {
        let base = segment.split('?').next().unwrap_or(segment);

        if base == "sse" {
            return McpTransportKind::Sse;
        }
    }

    McpTransportKind::Http
}

/// Parses `.env` style key-value lines and interpolates placeholders in values.
pub fn parse_env_file(text: &str, ctx: &McpInterpolateContext) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();

        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let stripped = line.strip_prefix("export ").unwrap_or(line);

        let Some((raw_key, raw_val)) = stripped.split_once('=') else {
            continue;
        };

        let key = raw_key.trim();

        if key.is_empty() {
            continue;
        }

        let mut val = raw_val.trim();

        if val.len() >= 2
            && ((val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\'')))
        {
            val = &val[1..val.len() - 1];
        }

        out.insert(key.to_string(), interpolate_mcp_string(val, ctx));
    }

    out
}

/// Leniently parses `mcp-disabled.json` (`{ "disabled": ["name", ...] }`).
pub fn parse_disabled_names(text: Option<&str>) -> BTreeSet<String> {
    let Some(raw) = text else {
        return BTreeSet::new();
    };

    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw) else {
        return BTreeSet::new();
    };

    let Some(Value::Array(items)) = obj.get("disabled") else {
        return BTreeSet::new();
    };

    items
        .iter()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect()
}

/// Loads stdio `envFile` entries and merges explicit `env` overrides on top.
pub(crate) fn load_stdio_env(
    name: &str,
    obj: &Map<String, Value>,
    ctx: &McpInterpolateContext,
    config_dir: Option<&Path>,
    read_file: Option<FileReader<'_>>,
    warnings: &mut Vec<String>,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    let env_file_raw = value_as_string(obj.get("envFile")).trim().to_string();

    if !env_file_raw.is_empty() {
        let expanded = interpolate_mcp_string(&env_file_raw, ctx);
        let expanded_path = PathBuf::from(&expanded);
        let base_dir = config_dir.unwrap_or(&ctx.workspace_folder);
        let resolved = if expanded_path.is_absolute() {
            expanded_path
        } else {
            base_dir.join(expanded_path)
        };

        let text = match read_file {
            Some(reader) => reader(&resolved),
            None => std::fs::read_to_string(&resolved).ok(),
        };

        match text {
            Some(content) => env.extend(parse_env_file(&content, ctx)),
            None => warnings.push(format!(
                "server {name}: envFile not readable: {}",
                resolved.display()
            )),
        }
    }

    env.extend(interpolate_map(obj.get("env"), ctx));
    env
}
