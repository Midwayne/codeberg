use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use url::Url;

pub(super) struct InterpolateContext<'a> {
    pub env: &'a BTreeMap<String, String>,
    pub workspace_folder: String,
    pub user_home: String,
}

/// Parse one MCP server entry and infer its transport kind (`stdio`, `http`, or `sse`).
pub(super) fn parse_server_kind(
    name: &str,
    raw: &Value,
    ctx: &InterpolateContext<'_>,
    file: &Path,
    warnings: &mut Vec<String>,
) -> Option<&'static str> {
    let Some(obj) = raw.as_object() else {
        warnings.push(format!(
            "{}: server {name}: entry must be an object",
            file.display()
        ));
        return None;
    };

    if is_truthy(obj.get("disabled")) || obj.get("enabled").is_some_and(is_explicit_false) {
        return None;
    }

    let mut kind = match obj.get("type").and_then(Value::as_str).map(str::trim) {
        Some(raw_type) if !raw_type.is_empty() => match normalize_kind(raw_type) {
            Some(k) => Some(k),
            None => {
                warnings.push(format!(
                    "{}: server {name}: unknown type \"{raw_type}\"",
                    file.display()
                ));
                return None;
            }
        },
        _ => None,
    };

    let command = interpolate(&value_to_string(obj.get("command")), ctx)
        .trim()
        .to_owned();
    let url = interpolate(&value_to_string(obj.get("url")), ctx)
        .trim()
        .to_owned();

    if kind.is_none() {
        if !command.is_empty() {
            kind = Some("stdio");
        } else if !url.is_empty() {
            kind = Some(infer_url_kind(&url));
        }
    }

    match kind {
        Some("stdio") if command.is_empty() => {
            warnings.push(format!(
                "{}: server {name}: stdio transport requires command",
                file.display()
            ));
            None
        }
        Some(k @ ("http" | "sse")) if url.is_empty() => {
            warnings.push(format!(
                "{}: server {name}: {k} transport requires url",
                file.display()
            ));
            None
        }
        Some(k) => Some(k),
        None => {
            warnings.push(format!(
                "{}: server {name}: needs a command (stdio) or url (http/sse)",
                file.display()
            ));
            None
        }
    }
}

fn normalize_kind(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "stdio" | "stdio-transport" => Some("stdio"),
        "http" | "streamable-http" | "streamablehttp" => Some("http"),
        "sse" | "server-sent-events" => Some("sse"),
        _ => None,
    }
}

fn infer_url_kind(url: &str) -> &'static str {
    if let Ok(parsed) = Url::parse(url) {
        let trimmed = parsed.path().trim_end_matches('/');
        if trimmed == "/sse" || trimmed.ends_with("/sse") {
            return "sse";
        }
    }

    let lower = url.to_ascii_lowercase();
    if lower.ends_with("/sse") || lower.contains("/sse?") || lower.contains("/sse/") {
        "sse"
    } else {
        "http"
    }
}

fn interpolate(value: &str, ctx: &InterpolateContext<'_>) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;

    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };

        let token = after[..end].trim();
        if !token.starts_with("input:") {
            let key = token.strip_prefix("env:").unwrap_or(token);
            let replacement = match key {
                "workspaceFolder" | "workspaceRoot" => ctx.workspace_folder.as_str(),
                "userHome" | "home" => ctx.user_home.as_str(),
                other => ctx.env.get(other).map(String::as_str).unwrap_or(""),
            };
            out.push_str(replacement);
        }

        rest = &after[end + 1..];
    }

    out.push_str(rest);
    out
}

fn is_truthy(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(true)))
        || matches!(value, Some(Value::Number(n)) if n.as_i64() == Some(1))
        || matches!(value, Some(Value::String(s)) if s == "true" || s == "1")
}

fn is_explicit_false(value: &Value) -> bool {
    matches!(value, Value::Bool(false))
        || matches!(value, Value::Number(n) if n.as_i64() == Some(0))
        || matches!(value, Value::String(s) if s == "false" || s == "0")
}

fn value_to_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}
