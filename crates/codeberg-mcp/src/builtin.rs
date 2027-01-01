//! Built-in multi-database MCP server (`dbmcp`) configuration builder.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::config_values::{env_enabled, expand_home};
use crate::types::{McpServerConfig, McpTransportConfig};

/// MCP server name for the built-in multi-db server (`mcp_databases_<tool>`).
pub const DBMCP_SERVER_NAME: &str = "databases";

const SPEC_NAMES: &[&str] = &["spec.yml", "spec.yaml"];
const WALK_LIMIT: usize = 8;

/// Input options for resolving the optional built-in `dbmcp` server config.
pub struct BuiltinDatabaseOptions<'a> {
    pub env: &'a BTreeMap<String, String>,
    pub home: &'a Path,
    pub user_home: &'a Path,
    pub cwd: &'a Path,
    pub exists: &'a dyn Fn(&Path) -> bool,
}

/// Result of attempting to resolve the built-in `dbmcp` server config.
#[derive(Debug, Clone, Default)]
pub struct BuiltinDatabaseResult {
    pub server: Option<McpServerConfig>,
    pub warnings: Vec<String>,
}

/// Builds the built-in `dbmcp` server config when `CODEBERG_DBMCP_USE` is enabled.
///
/// Requires both a spec file (`CODEBERG_DBMCP_SPEC`, or `spec.yml`/`spec.yaml` in `home`)
/// and the `dbmcp` binary (`CODEBERG_DBMCP_BIN`, or `build/dbmcp` under a Codeberg checkout).
/// Forwards the full `env` map so `${VAR}` placeholders in `spec.yml` expand inside `dbmcp`.
pub fn builtin_database_server(opts: &BuiltinDatabaseOptions<'_>) -> BuiltinDatabaseResult {
    let mut warnings = Vec::new();

    if !env_enabled(opts.env.get("CODEBERG_DBMCP_USE").map(String::as_str)) {
        return BuiltinDatabaseResult {
            server: None,
            warnings,
        };
    }

    let spec = resolve_spec(opts);
    let bin = resolve_binary(opts);

    if spec.is_none() {
        warnings.push(format!(
            "database MCP is enabled but no spec file was found ({}). Add spec.yml to the codeberg config directory.",
            spec_hint(opts)
        ));
    }

    if bin.is_none() {
        let explicit = trimmed_env(opts.env, "CODEBERG_DBMCP_BIN");
        let where_hint = explicit.map_or_else(
            || "build/dbmcp under the codeberg checkout".to_string(),
            |path| expand_home(path, opts.user_home).display().to_string(),
        );

        warnings.push(format!(
            "database MCP is enabled but the dbmcp binary was not found ({where_hint}). Run `make build-dbmcp` or set CODEBERG_DBMCP_BIN."
        ));
    }

    let (Some(spec_path), Some(bin_path)) = (spec, bin) else {
        return BuiltinDatabaseResult {
            server: None,
            warnings,
        };
    };

    let server = McpServerConfig {
        name: DBMCP_SERVER_NAME.to_string(),
        transport: McpTransportConfig::Stdio {
            command: bin_path.to_string_lossy().into_owned(),
            args: vec![
                "-spec".to_string(),
                spec_path.to_string_lossy().into_owned(),
            ],
            // Forward env so spec ${VAR} placeholders expand inside the dbmcp process.
            env: opts.env.clone(),
            cwd: None,
        },
        disabled: false,
        timeout_ms: None,
    };

    BuiltinDatabaseResult {
        server: Some(server),
        warnings,
    }
}

fn trimmed_env<'a>(env: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    env.get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn spec_hint(opts: &BuiltinDatabaseOptions<'_>) -> String {
    if let Some(explicit) = trimmed_env(opts.env, "CODEBERG_DBMCP_SPEC") {
        return expand_home(explicit, opts.user_home).display().to_string();
    }

    SPEC_NAMES
        .iter()
        .map(|name| opts.home.join(name).display().to_string())
        .collect::<Vec<_>>()
        .join(" or ")
}

fn resolve_explicit_path(raw: &str, opts: &BuiltinDatabaseOptions<'_>) -> Option<PathBuf> {
    let expanded = expand_home(raw, opts.user_home);
    let abs = if expanded.is_absolute() {
        expanded
    } else {
        opts.cwd.join(expanded)
    };

    (opts.exists)(&abs).then_some(abs)
}

fn resolve_spec(opts: &BuiltinDatabaseOptions<'_>) -> Option<PathBuf> {
    if let Some(explicit) = trimmed_env(opts.env, "CODEBERG_DBMCP_SPEC") {
        return resolve_explicit_path(explicit, opts);
    }

    SPEC_NAMES
        .iter()
        .map(|name| opts.home.join(name))
        .find(|candidate| (opts.exists)(candidate))
}

fn resolve_binary(opts: &BuiltinDatabaseOptions<'_>) -> Option<PathBuf> {
    if let Some(explicit) = trimmed_env(opts.env, "CODEBERG_DBMCP_BIN") {
        return resolve_explicit_path(explicit, opts);
    }

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));

    find_builtin_dbmcp_binary(opts.cwd, exe_dir.as_deref(), opts.exists)
}

/// Searches upward from `cwd`, then `exe_dir` (when provided), for a Codeberg root containing `build/dbmcp`.
pub fn find_builtin_dbmcp_binary(
    cwd: &Path,
    exe_dir: Option<&Path>,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(found) = find_built_binary(cwd, exists) {
        return Some(found);
    }

    exe_dir.and_then(|dir| find_built_binary(dir, exists))
}

const DBMCP_CANDIDATES_WINDOWS: &[&str] = &["build/dbmcp.exe", "build/dbmcp"];
const DBMCP_CANDIDATES_UNIX: &[&str] = &["build/dbmcp"];

fn built_binary_candidates(is_windows: bool) -> &'static [&'static str] {
    if is_windows {
        DBMCP_CANDIDATES_WINDOWS
    } else {
        DBMCP_CANDIDATES_UNIX
    }
}

fn find_built_binary_in_dir(
    dir: &Path,
    candidates: &[&str],
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    candidates
        .iter()
        .map(|rel| dir.join(rel))
        .find(|candidate| exists(candidate))
}

fn looks_like_codeberg_root(
    dir: &Path,
    candidates: &[&str],
    exists: &dyn Fn(&Path) -> bool,
) -> bool {
    if exists(&dir.join("third_party/multi-db-mcp-server/go.mod")) {
        return true;
    }

    if exists(&dir.join("Cargo.toml")) && exists(&dir.join("backend")) {
        return true;
    }

    if exists(&dir.join("Makefile")) && (exists(&dir.join("backend")) || exists(&dir.join("agent")))
    {
        return true;
    }

    if exists(&dir.join("web-ui")) && find_built_binary_in_dir(dir, candidates, exists).is_some() {
        return true;
    }

    exists(&dir.join("agent")) && exists(&dir.join("core"))
}

fn find_built_binary(start: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    find_built_binary_with(start, built_binary_candidates(cfg!(windows)), exists)
}

fn find_built_binary_with(
    start: &Path,
    candidates: &[&str],
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut dir = start.to_path_buf();

    for _ in 0..WALK_LIMIT {
        if !seen.insert(dir.clone()) {
            break;
        }

        if looks_like_codeberg_root(&dir, candidates, exists) {
            if let Some(bin) = find_built_binary_in_dir(&dir, candidates, exists) {
                return Some(bin);
            }
        }

        let Some(parent) = dir.parent() else {
            break;
        };

        if parent == dir {
            break;
        }

        dir = parent.to_path_buf();
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_auto_discovery_prefers_dbmcp_exe_and_falls_back_to_dbmcp() {
        let root = PathBuf::from("/workspace/codeberg");
        let exe = root.join("build/dbmcp.exe");
        let unix = root.join("build/dbmcp");
        let web_ui = root.join("web-ui");

        let only_exe = |p: &Path| p == web_ui || p == exe;
        assert_eq!(
            find_built_binary_with(&root, built_binary_candidates(true), &only_exe),
            Some(exe.clone())
        );

        let both = |p: &Path| p == web_ui || p == exe || p == unix;
        assert_eq!(
            find_built_binary_with(&root, built_binary_candidates(true), &both),
            Some(exe.clone())
        );

        let only_unix = |p: &Path| p == web_ui || p == unix;
        assert_eq!(
            find_built_binary_with(&root, built_binary_candidates(true), &only_unix),
            Some(unix.clone())
        );
        assert_eq!(
            find_built_binary_with(&root, built_binary_candidates(false), &only_exe),
            None
        );
        assert_eq!(
            find_built_binary_with(&root, built_binary_candidates(false), &only_unix),
            Some(unix)
        );
    }
}
