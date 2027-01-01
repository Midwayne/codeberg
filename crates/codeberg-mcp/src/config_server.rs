//! Individual MCP server entry parser extracted from `config_parse`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::config_env::{infer_url_kind, load_stdio_env, normalize_kind};
use crate::config_parse::ParseMcpJsonOptions;
use crate::config_values::{
    interpolate_map, interpolate_mcp_string, is_explicit_false, is_truthy, value_as_string,
    value_as_string_array,
};
use crate::types::{McpInterpolateContext, McpServerConfig, McpTransportConfig, McpTransportKind};

/// Result of parsing a single entry under `mcpServers` or `servers`.
pub(crate) enum ParsedServer {
    Enabled(McpServerConfig),
    Suppressed,
    Invalid,
}

/// Parses one entry under `mcpServers` or `servers`.
pub(crate) fn parse_server(
    name: &str,
    raw: &Value,
    ctx: &McpInterpolateContext,
    opts: &ParseMcpJsonOptions<'_>,
    warnings: &mut Vec<String>,
) -> ParsedServer {
    let Some(obj) = raw.as_object() else {
        warnings.push(format!("server {name}: entry must be an object"));

        return ParsedServer::Invalid;
    };

    let suppressed = is_truthy(obj.get("disabled"))
        || obj
            .get("enabled")
            .is_some_and(|v| is_explicit_false(Some(v)));

    if suppressed {
        return ParsedServer::Suppressed;
    }

    let Some(kind) = resolve_transport_kind(name, obj, ctx, warnings) else {
        return ParsedServer::Invalid;
    };
    let timeout_ms = parse_timeout_ms(name, obj, warnings);
    let Some(transport) = parse_transport(name, kind, obj, ctx, opts, warnings) else {
        return ParsedServer::Invalid;
    };

    ParsedServer::Enabled(McpServerConfig {
        name: name.to_string(),
        transport,
        disabled: false,
        timeout_ms,
    })
}

fn resolve_transport_kind(
    name: &str,
    obj: &Map<String, Value>,
    ctx: &McpInterpolateContext,
    warnings: &mut Vec<String>,
) -> Option<McpTransportKind> {
    if let Some(raw_type) = obj.get("type").and_then(Value::as_str) {
        let trimmed = raw_type.trim();

        if !trimmed.is_empty() {
            match normalize_kind(trimmed) {
                Some(kind) => return Some(kind),
                None => {
                    warnings.push(format!("server {name}: unknown type {raw_type:?}"));

                    return None;
                }
            }
        }
    }

    let command = interpolate_mcp_string(value_as_string(obj.get("command")).trim(), ctx);
    let url = interpolate_mcp_string(value_as_string(obj.get("url")).trim(), ctx);

    if !command.is_empty() {
        return Some(McpTransportKind::Stdio);
    }

    if !url.is_empty() {
        return Some(infer_url_kind(&url));
    }

    warnings.push(format!(
        "server {name}: needs a command (stdio) or url (http/sse)"
    ));

    None
}

fn parse_transport(
    name: &str,
    kind: McpTransportKind,
    obj: &Map<String, Value>,
    ctx: &McpInterpolateContext,
    opts: &ParseMcpJsonOptions<'_>,
    warnings: &mut Vec<String>,
) -> Option<McpTransportConfig> {
    match kind {
        McpTransportKind::Stdio => parse_stdio(name, obj, ctx, opts, warnings),
        McpTransportKind::Http => parse_url(name, kind, obj, ctx, warnings)
            .map(|(url, headers)| McpTransportConfig::StreamableHttp { url, headers }),
        McpTransportKind::Sse => parse_url(name, kind, obj, ctx, warnings)
            .map(|(url, headers)| McpTransportConfig::Sse { url, headers }),
    }
}

fn parse_url(
    name: &str,
    kind: McpTransportKind,
    obj: &Map<String, Value>,
    ctx: &McpInterpolateContext,
    warnings: &mut Vec<String>,
) -> Option<(String, BTreeMap<String, String>)> {
    let url = interpolate_mcp_string(value_as_string(obj.get("url")).trim(), ctx);

    if url.is_empty() {
        warnings.push(format!(
            "server {name}: {} transport requires url",
            kind.as_str()
        ));

        return None;
    }

    Some((url, interpolate_map(obj.get("headers"), ctx)))
}

fn parse_stdio(
    name: &str,
    obj: &Map<String, Value>,
    ctx: &McpInterpolateContext,
    opts: &ParseMcpJsonOptions<'_>,
    warnings: &mut Vec<String>,
) -> Option<McpTransportConfig> {
    let command = interpolate_mcp_string(value_as_string(obj.get("command")).trim(), ctx);

    if command.is_empty() {
        warnings.push(format!("server {name}: stdio transport requires command"));

        return None;
    }

    let args = value_as_string_array(obj.get("args"))
        .into_iter()
        .map(|arg| interpolate_mcp_string(&arg, ctx))
        .collect();
    let env = load_stdio_env(name, obj, ctx, opts.config_dir, opts.read_file, warnings);
    let cwd_raw = value_as_string(obj.get("cwd")).trim().to_string();
    let cwd = (!cwd_raw.is_empty()).then(|| PathBuf::from(interpolate_mcp_string(&cwd_raw, ctx)));

    Some(McpTransportConfig::Stdio {
        command,
        args,
        env,
        cwd,
    })
}

fn parse_timeout_ms(
    name: &str,
    obj: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> Option<u64> {
    let raw = obj.get("timeoutMs").or_else(|| obj.get("timeout_ms"))?;

    match raw.as_u64() {
        Some(ms) if ms > 0 => Some(ms),
        _ => {
            warnings.push(format!(
                "server {name}: timeoutMs must be a positive integer"
            ));

            None
        }
    }
}
