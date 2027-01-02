//! Layered MCP configuration merging and deterministic SHA-256 fingerprinting.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::builtin::{builtin_database_server, BuiltinDatabaseOptions, DBMCP_SERVER_NAME};
use crate::config_discover::{load_mcp_file, MergeContext, MCP_FILE};
use crate::config_env::parse_disabled_names;
use crate::config_values::{env_enabled, env_flag, expand_home, split_list};
use crate::types::{McpConfig, McpServerConfig};

pub use crate::config_discover::{
    discover_mcp_config_paths, find_git_root, indexed_roots_from_env, McpConfigIo,
};

const MCP_DISABLED_FILE: &str = "mcp-disabled.json";

/// Resolves MCP configuration from environment variables and layered `mcp.json` files.
pub fn mcp_config_from_env(
    env: &BTreeMap<String, String>,
    cwd: &Path,
    user_home: &Path,
    io: &McpConfigIo<'_>,
) -> McpConfig {
    let user_enabled = env_flag(env.get("CODEBERG_MCP_USE").map(String::as_str), true);
    let db_enabled = env_enabled(env.get("CODEBERG_DBMCP_USE").map(String::as_str));

    if !user_enabled && !db_enabled {
        return disabled_config();
    }

    let home = trimmed_path(env, "CODEBERG_HOME").unwrap_or_else(|| user_home.join(".codeberg"));
    let project_home = trimmed_path(env, "CODEBERG_PROJECT_HOME");
    let disabled_names = load_disabled_names(project_home.as_deref(), io.read_file);

    let mut warnings = Vec::new();
    let mut merged: BTreeMap<String, McpServerConfig> = BTreeMap::new();
    let mut sources: BTreeMap<String, PathBuf> = BTreeMap::new();

    add_builtin(
        env,
        project_home.as_deref().unwrap_or(&home),
        user_home,
        cwd,
        io.exists,
        &disabled_names,
        &mut merged,
        &mut warnings,
    );

    let mut files = Vec::new();

    if user_enabled {
        let roots = indexed_roots_from_env(env);
        let extra = extra_config_paths(env, user_home);
        files = discover_mcp_config_paths(&home, &roots, cwd, &extra, io.exists);

        if let Some(proj_dir) = &project_home {
            let project_file = proj_dir.join(MCP_FILE);

            if (io.exists)(&project_file) {
                files.push(project_file);
            }
        }

        let fallback_workspace = roots.first().map(PathBuf::as_path).unwrap_or(cwd);
        let merge = MergeContext {
            env,
            user_home,
            fallback_workspace,
            has_project_home: project_home.is_some(),
            read_file: io.read_file,
        };

        for file in &files {
            load_mcp_file(file, &merge, &mut merged, &mut sources, &mut warnings);
        }
    }

    let (servers, disabled_servers) = split_disabled(merged, &disabled_names);
    let fingerprint = compute_fingerprint(true, &servers, &disabled_servers);

    McpConfig {
        enabled: true,
        servers,
        disabled_servers,
        files,
        sources,
        warnings,
        fingerprint,
    }
}

/// Computes a deterministic SHA-256 hex digest over `enabled`, active servers, and disabled servers.
pub fn compute_fingerprint(
    enabled: bool,
    servers: &[McpServerConfig],
    disabled_servers: &[McpServerConfig],
) -> String {
    let mut sorted: Vec<&McpServerConfig> = servers.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));

    let mut sorted_disabled: Vec<&McpServerConfig> = disabled_servers.iter().collect();
    sorted_disabled.sort_by(|a, b| a.name.cmp(&b.name));

    let payload = serde_json::json!({
        "enabled": enabled,
        "servers": sorted,
        "disabledServers": sorted_disabled,
    });
    let canonical = serde_json::to_vec(&payload).unwrap_or_default();

    let mut hasher = Sha256::new();
    hasher.update(&canonical);

    hex::encode(hasher.finalize())
}

fn trimmed_path(env: &BTreeMap<String, String>, key: &str) -> Option<PathBuf> {
    env.get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn extra_config_paths(env: &BTreeMap<String, String>, user_home: &Path) -> Vec<PathBuf> {
    env.get("CODEBERG_MCP_CONFIG")
        .map(|raw| split_list(raw))
        .unwrap_or_default()
        .into_iter()
        .map(|entry| expand_home(&entry, user_home))
        .collect()
}

fn load_disabled_names(
    project_home: Option<&Path>,
    read_file: &dyn Fn(&Path) -> Option<String>,
) -> BTreeSet<String> {
    project_home
        .map(|dir| {
            let text = read_file(&dir.join(MCP_DISABLED_FILE));
            parse_disabled_names(text.as_deref())
        })
        .unwrap_or_default()
}

fn disabled_config() -> McpConfig {
    let servers = Vec::new();
    let disabled_servers = Vec::new();
    let fingerprint = compute_fingerprint(false, &servers, &disabled_servers);

    McpConfig {
        enabled: false,
        servers,
        disabled_servers,
        files: Vec::new(),
        sources: BTreeMap::new(),
        warnings: Vec::new(),
        fingerprint,
    }
}

#[allow(clippy::too_many_arguments)]
fn add_builtin(
    env: &BTreeMap<String, String>,
    home: &Path,
    user_home: &Path,
    cwd: &Path,
    exists: &dyn Fn(&Path) -> bool,
    disabled_names: &BTreeSet<String>,
    merged: &mut BTreeMap<String, McpServerConfig>,
    warnings: &mut Vec<String>,
) {
    let result = builtin_database_server(&BuiltinDatabaseOptions {
        env,
        home,
        user_home,
        cwd,
        exists,
    });

    if !disabled_names.contains(DBMCP_SERVER_NAME) {
        warnings.extend(result.warnings);
    }

    if let Some(server) = result.server {
        merged.insert(server.name.clone(), server);
    }
}

fn split_disabled(
    merged: BTreeMap<String, McpServerConfig>,
    disabled_names: &BTreeSet<String>,
) -> (Vec<McpServerConfig>, Vec<McpServerConfig>) {
    let mut enabled = Vec::new();
    let mut disabled = Vec::new();

    for mut server in merged.into_values() {
        if server.disabled || disabled_names.contains(&server.name) {
            server.disabled = true;
            disabled.push(server);
        } else {
            enabled.push(server);
        }
    }

    (enabled, disabled)
}
