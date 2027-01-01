use super::ExtensionsQuery;
use indexmap::IndexMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const DBMCP_SERVER_NAME: &str = "databases";
const WALK_LIMIT: usize = 8;

/// Register the built-in `databases` MCP server when `CODEBERG_DBMCP_USE` is enabled.
pub(super) fn add_builtin_database(
    query: &ExtensionsQuery,
    disabled: &HashSet<String>,
    merged: &mut IndexMap<String, &'static str>,
    warnings: &mut Vec<String>,
) {
    let base_home = query
        .project_home
        .as_deref()
        .unwrap_or(&query.codeberg_home);
    let spec = resolve_dbmcp_spec(query, base_home);
    let bin = resolve_dbmcp_bin(query);

    if !disabled.contains(DBMCP_SERVER_NAME) {
        if spec.is_none() {
            warnings.push(format!(
                "database MCP is enabled but no spec file was found ({}). Add spec.yml to the codeberg config directory.",
                base_home.join("spec.yml").display()
            ));
        }

        if bin.is_none() {
            warnings.push(
                "database MCP is enabled but the dbmcp binary was not found (build/dbmcp under the codeberg checkout). Run `make build-dbmcp` or set CODEBERG_DBMCP_BIN.".to_owned(),
            );
        }
    }

    if spec.is_some() && bin.is_some() {
        merged.insert(DBMCP_SERVER_NAME.to_owned(), "stdio");
    }
}

pub(super) fn expand_home(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        return home.to_path_buf();
    }

    if let Some(rest) = path.strip_prefix("~/") {
        return home.join(rest);
    }

    PathBuf::from(path)
}

fn resolve_dbmcp_spec(query: &ExtensionsQuery, home: &Path) -> Option<PathBuf> {
    if let Some(explicit) = query
        .env
        .get("CODEBERG_DBMCP_SPEC")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let expanded = expand_home(explicit, &query.user_home);
        let path = if expanded.is_absolute() {
            expanded
        } else {
            query.cwd.join(expanded)
        };
        return path.exists().then_some(path);
    }

    ["spec.yml", "spec.yaml"]
        .into_iter()
        .map(|name| home.join(name))
        .find(|path| path.exists())
}

fn resolve_dbmcp_bin(query: &ExtensionsQuery) -> Option<PathBuf> {
    if let Some(explicit) = query
        .env
        .get("CODEBERG_DBMCP_BIN")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let expanded = expand_home(explicit, &query.user_home);
        let path = if expanded.is_absolute() {
            expanded
        } else {
            query.cwd.join(expanded)
        };
        return path.exists().then_some(path);
    }

    let mut dir = query.cwd.clone();
    for _ in 0..WALK_LIMIT {
        let bin = dir.join("build").join("dbmcp");
        let looks_like_root = dir.join("third_party/multi-db-mcp-server/go.mod").exists()
            || (dir.join("Makefile").exists() && dir.join("agent").exists())
            || (dir.join("agent").exists() && dir.join("core").exists());

        if looks_like_root && bin.exists() {
            return Some(bin);
        }

        if !dir.pop() {
            break;
        }
    }

    None
}
