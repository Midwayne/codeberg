//! Value parsing, env-flag rules, and `${VAR}` interpolation helpers for MCP configuration.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::types::McpInterpolateContext;

/// Default-on style boolean flag matching `agent/src/core/env-flag.ts`.
pub fn env_flag(value: Option<&str>, fallback: bool) -> bool {
    let Some(raw) = value else {
        return fallback;
    };

    let trimmed = raw.trim();

    if trimmed.is_empty() {
        return fallback;
    }

    !is_off_spelling(trimmed)
}

/// Opt-in boolean flag matching `envEnabled` in `agent/src/core/env-flag.ts`.
pub fn env_enabled(value: Option<&str>) -> bool {
    let Some(raw) = value else {
        return false;
    };

    is_on_spelling(raw.trim())
}

fn is_on_spelling(text: &str) -> bool {
    matches!(
        text.to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes"
    )
}

fn is_off_spelling(text: &str) -> bool {
    matches!(
        text.to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

/// Splits a comma-separated environment variable list into non-empty trimmed entries.
pub fn split_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Expands a leading `~` or `~/` against `user_home`.
pub fn expand_home(path: &str, user_home: &Path) -> PathBuf {
    if path == "~" {
        return user_home.to_path_buf();
    }

    if let Some(rest) = path.strip_prefix("~/") {
        return user_home.join(rest);
    }

    PathBuf::from(path)
}

/// Expands Cursor/VS Code placeholders (`${env:NAME}`, `${NAME}`, `${workspaceFolder}`, `${userHome}`).
pub fn interpolate_mcp_string(input: &str, ctx: &McpInterpolateContext) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];

        let Some(end) = after_open.find('}') else {
            out.push_str(&rest[start..]);

            return out;
        };

        let token = after_open[..end].trim();

        if token.is_empty() {
            out.push_str(&rest[start..start + 2 + end + 1]);
        } else {
            out.push_str(&resolve_placeholder(token, ctx));
        }

        rest = &after_open[end + 1..];
    }

    out.push_str(rest);
    out
}

fn resolve_placeholder(raw: &str, ctx: &McpInterpolateContext) -> String {
    if raw.starts_with("input:") {
        return String::new();
    }

    let key = raw.strip_prefix("env:").unwrap_or(raw);

    match key {
        "workspaceFolder" | "workspaceRoot" => ctx.workspace_folder.to_string_lossy().into_owned(),
        "userHome" | "home" => ctx.user_home.to_string_lossy().into_owned(),
        _ => ctx.env.get(key).cloned().unwrap_or_default(),
    }
}

/// Interpolates a JSON object into a sorted `BTreeMap<String, String>`.
pub fn interpolate_map(
    raw: Option<&Value>,
    ctx: &McpInterpolateContext,
) -> BTreeMap<String, String> {
    let Some(map) = raw.and_then(Value::as_object) else {
        return BTreeMap::new();
    };

    let mut out = BTreeMap::new();

    for (key, value) in map {
        let string_val = value_as_string(Some(value));
        out.insert(key.clone(), interpolate_mcp_string(&string_val, ctx));
    }

    out
}

/// Converts a JSON scalar to a string matching JS `v == null ? '' : String(v)`.
pub fn value_as_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// Converts a JSON array to strings matching JS `asStringArray`.
pub fn value_as_string_array(value: Option<&Value>) -> Vec<String> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };

    items
        .iter()
        .map(|item| value_as_string(Some(item)))
        .collect()
}

/// Interprets truthy JSON boolean/numeric/string flags matching `config/values.ts`.
pub fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() == Some(1.0),
        Some(Value::String(s)) => s == "true" || s == "1",
        _ => false,
    }
}

/// Interprets explicit false JSON flags matching `config/values.ts`.
pub fn is_explicit_false(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => !*b,
        Some(Value::Number(n)) => n.as_f64() == Some(0.0),
        Some(Value::String(s)) => s == "false" || s == "0",
        _ => false,
    }
}
