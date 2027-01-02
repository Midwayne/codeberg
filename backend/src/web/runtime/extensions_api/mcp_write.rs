//! MCP server validation and atomic `mcp.json` registration for `POST /api/extensions`.
use super::write::AddError;
use codeberg_d::local_views::extensions::ExtensionsQuery;
use codeberg_d::local_views::DEFAULT_JSON_LIMIT;
use codeberg_d::platform;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

pub(super) fn write_mcp(
    root: &Path,
    name: &str,
    config: Value,
    query: &ExtensionsQuery,
) -> Result<(), AddError> {
    let workspace = query
        .indexed_roots
        .first()
        .unwrap_or(&query.cwd)
        .to_string_lossy();
    let user_home = query.user_home.to_string_lossy();
    validate_mcp_config(&config, &query.env, &workspace, &user_home)
        .map_err(AddError::BadRequest)?;

    let root_dir = platform::ensure_dir_nofollow(root).map_err(AddError::Io)?;
    let existing = platform::read_bounded_in(&root_dir, "mcp.json", DEFAULT_JSON_LIMIT)
        .map_err(AddError::Io)?;

    let mut document: Map<String, Value> = match existing {
        None => Map::new(),
        Some(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) => map,
            Ok(_) => {
                return Err(AddError::BadRequest(
                    "Existing MCP configuration must be an object.".to_owned(),
                ));
            }
            Err(err) => {
                return Err(AddError::BadRequest(format!(
                    "Existing MCP configuration is not valid JSON. ({err})"
                )));
            }
        },
    };

    let duplicate = ["mcpServers", "servers"].iter().any(|section| {
        document
            .get(*section)
            .and_then(Value::as_object)
            .is_some_and(|entries| entries.contains_key(name))
    });
    if duplicate {
        return Err(AddError::BadRequest(
            "An MCP server with this name already exists in this scope.".to_owned(),
        ));
    }

    let servers = match document.get_mut("mcpServers") {
        Some(Value::Object(map)) => map,
        Some(_) => {
            return Err(AddError::BadRequest(
                "Existing MCP configuration must have an object mcpServers field.".to_owned(),
            ));
        }
        None => {
            document.insert("mcpServers".to_owned(), Value::Object(Map::new()));
            document
                .get_mut("mcpServers")
                .and_then(Value::as_object_mut)
                .expect("inserted mcpServers map")
        }
    };
    servers.insert(name.to_owned(), config);

    let mut bytes = serde_json::to_vec_pretty(&Value::Object(document))
        .map_err(|err| AddError::Io(io::Error::other(err)))?;
    bytes.push(b'\n');

    platform::write_atomic(&root_dir, root, "mcp.json", &bytes).map_err(AddError::Io)?;

    Ok(())
}

fn validate_mcp_config(
    raw: &Value,
    env: &BTreeMap<String, String>,
    workspace: &str,
    user_home: &str,
) -> Result<(), String> {
    let Some(obj) = raw.as_object() else {
        return Err("Provide an enabled MCP server with a command or URL.".to_owned());
    };

    let disabled = matches!(obj.get("disabled"), Some(Value::Bool(true)))
        || matches!(obj.get("disabled"), Some(Value::Number(n)) if n.as_i64() == Some(1))
        || matches!(obj.get("disabled"), Some(Value::String(s)) if s == "true" || s == "1");
    let explicit_false = matches!(obj.get("enabled"), Some(Value::Bool(false)))
        || matches!(obj.get("enabled"), Some(Value::Number(n)) if n.as_i64() == Some(0))
        || matches!(obj.get("enabled"), Some(Value::String(s)) if s == "false" || s == "0");

    if disabled || explicit_false {
        return Err("Provide an enabled MCP server with a command or URL.".to_owned());
    }

    let kind = match obj.get("type").and_then(Value::as_str).map(str::trim) {
        None | Some("") => None,
        Some(raw_type) => match raw_type.to_ascii_lowercase().replace('_', "-").as_str() {
            "stdio" | "stdio-transport" => Some("stdio"),
            "http" | "streamable-http" | "streamablehttp" => Some("http"),
            "sse" | "server-sent-events" => {
                return Err(
                    "The legacy \"sse\" MCP transport has been retired. Use Streamable HTTP (\"http\") instead."
                        .to_owned(),
                );
            }
            _ => return Err(format!("unknown type \"{raw_type}\"")),
        },
    };

    let command = interpolate(obj.get("command"), env, workspace, user_home);
    let url = interpolate(obj.get("url"), env, workspace, user_home);

    match kind {
        Some("stdio") if command.is_empty() => Err("stdio transport requires command".to_owned()),
        Some("http") if url.is_empty() => Err("http transport requires url".to_owned()),
        None if command.is_empty() && url.is_empty() => {
            Err("Provide an enabled MCP server with a command or URL.".to_owned())
        }
        _ => Ok(()),
    }
}

fn interpolate(
    raw: Option<&Value>,
    env: &BTreeMap<String, String>,
    workspace: &str,
    user_home: &str,
) -> String {
    let text = match raw {
        None | Some(Value::Null) => return String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    };

    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();

    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out.trim().to_owned();
        };

        let token = after[..end].trim();
        if !token.starts_with("input:") {
            let key = token.strip_prefix("env:").unwrap_or(token);
            let value = match key {
                "workspaceFolder" | "workspaceRoot" => workspace,
                "userHome" | "home" => user_home,
                other => env.get(other).map(String::as_str).unwrap_or(""),
            };
            out.push_str(value);
        }

        rest = &after[end + 1..];
    }

    out.push_str(rest);
    out.trim().to_owned()
}
