use super::super::io::{read_bounded_file, DEFAULT_JSON_LIMIT};
use super::super::LocalViewResult;
use super::mcp_builtin::{add_builtin_database, expand_home};
use super::mcp_parse::{parse_server_kind, InterpolateContext};
use super::skill_walk::read_disabled_names;
use super::{check_cancelled, ExtensionsQuery};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const WALK_LIMIT: usize = 8;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct McpEntry {
    pub name: String,
    pub kind: &'static str,
    pub enabled: bool,
    pub scope: &'static str,
}

pub(super) struct McpListing {
    pub enabled: bool,
    pub entries: Vec<McpEntry>,
    pub warnings: Vec<String>,
}

/// Resolve MCP entries across global, repository, extra, and project configs with zero spawns.
pub(super) fn load_mcp_listing(
    query: &ExtensionsQuery,
    cancel: Option<&AtomicBool>,
) -> LocalViewResult<McpListing> {
    check_cancelled(cancel)?;

    let user_enabled = env_flag(query.env.get("CODEBERG_MCP_USE"), true);
    let db_enabled = env_flag(query.env.get("CODEBERG_DBMCP_USE"), false);

    if !user_enabled && !db_enabled {
        return Ok(McpListing {
            enabled: false,
            entries: Vec::new(),
            warnings: Vec::new(),
        });
    }

    let disabled = match &query.project_home {
        Some(project_home) => read_disabled_names(project_home, "mcp"),
        None => HashSet::new(),
    };

    let mut merged: IndexMap<String, &'static str> = IndexMap::new();
    let mut sources: HashMap<String, PathBuf> = HashMap::new();
    let mut warnings = Vec::new();

    if db_enabled {
        add_builtin_database(query, &disabled, &mut merged, &mut warnings);
    }

    if user_enabled {
        let (files, fallback_workspace) = discover_mcp_files(query);
        for file in files {
            check_cancelled(cancel)?;
            load_mcp_file(
                &file,
                query,
                &fallback_workspace,
                &mut merged,
                &mut sources,
                &mut warnings,
            );
        }
    }

    let mut enabled_entries = Vec::new();
    let mut disabled_entries = Vec::new();

    for (name, kind) in merged {
        let scope = mcp_scope(
            sources.get(&name).map(PathBuf::as_path),
            &query.codeberg_home,
            query.project_home.as_deref(),
        );
        let is_enabled = !disabled.contains(&name);
        let entry = McpEntry {
            name,
            kind,
            enabled: is_enabled,
            scope,
        };

        if is_enabled {
            enabled_entries.push(entry);
        } else {
            disabled_entries.push(entry);
        }
    }

    enabled_entries.extend(disabled_entries);

    Ok(McpListing {
        enabled: true,
        entries: enabled_entries,
        warnings,
    })
}

fn discover_mcp_files(query: &ExtensionsQuery) -> (Vec<PathBuf>, PathBuf) {
    let mut candidates = vec![query.codeberg_home.join("mcp.json")];
    let roots = if query.indexed_roots.is_empty() {
        vec![find_git_root(&query.cwd)]
    } else {
        query.indexed_roots.clone()
    };

    for root in &roots {
        candidates.push(root.join(".cursor").join("mcp.json"));
        candidates.push(root.join(".codeberg").join("mcp.json"));
    }

    if let Some(extra) = query.env.get("CODEBERG_MCP_CONFIG") {
        for raw in extra.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            candidates.push(expand_home(raw, &query.user_home));
        }
    }

    if let Some(project_home) = &query.project_home {
        candidates.push(project_home.join("mcp.json"));
    }

    let existing = candidates
        .into_iter()
        .filter(|path| std::fs::symlink_metadata(path).is_ok())
        .collect();

    let workspace = roots.first().cloned().unwrap_or_else(|| query.cwd.clone());

    (existing, workspace)
}

fn load_mcp_file(
    file: &Path,
    query: &ExtensionsQuery,
    fallback_workspace: &Path,
    merged: &mut IndexMap<String, &'static str>,
    sources: &mut HashMap<String, PathBuf>,
    warnings: &mut Vec<String>,
) {
    let label = file.display();
    let Ok(Some(bytes)) = read_bounded_file(file, DEFAULT_JSON_LIMIT) else {
        warnings.push(format!("{label}: not readable"));
        return;
    };

    let parsed: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(error) => {
            warnings.push(format!("{label}: invalid JSON ({error})"));
            return;
        }
    };

    let Some(root) = parsed.as_object() else {
        warnings.push(format!("{label}: MCP config root must be a JSON object"));
        return;
    };

    let ctx = InterpolateContext {
        env: &query.env,
        workspace_folder: workspace_for_config(file, fallback_workspace)
            .to_string_lossy()
            .into_owned(),
        user_home: query.user_home.to_string_lossy().into_owned(),
    };

    // VS Code `servers` first, Cursor `mcpServers` second so native overrides alias.
    let mut entries: IndexMap<&str, &Value> = IndexMap::new();
    for key in ["servers", "mcpServers"] {
        if let Some(map) = root.get(key).and_then(Value::as_object) {
            for (name, value) in map {
                entries.insert(name.as_str(), value);
            }
        }
    }

    for (name, raw) in entries {
        if let Some(kind) = parse_server_kind(name, raw, &ctx, file, warnings) {
            sources.insert(name.to_owned(), file.to_path_buf());
            merged.insert(name.to_owned(), kind);
        }
    }
}

fn mcp_scope(
    file: Option<&Path>,
    codeberg_home: &Path,
    project_home: Option<&Path>,
) -> &'static str {
    let Some(file) = file else {
        return "project";
    };

    if project_home.is_some_and(|project| file == project.join("mcp.json")) {
        return "project";
    }

    if file == codeberg_home.join("mcp.json") {
        "global"
    } else {
        "repository"
    }
}

fn workspace_for_config(config_path: &Path, fallback: &Path) -> PathBuf {
    if let Some(dir) = config_path.parent() {
        if let Some(base) = dir.file_name().and_then(|n| n.to_str()) {
            if matches!(base, ".cursor" | ".codeberg") {
                if let Some(parent) = dir.parent() {
                    return parent.to_path_buf();
                }
            }
        }
    }

    fallback.to_path_buf()
}

fn find_git_root(start: &Path) -> PathBuf {
    let mut cur = start.to_path_buf();
    for _ in 0..WALK_LIMIT {
        if cur.join(".git").exists() {
            return cur;
        }
        if !cur.pop() {
            break;
        }
    }

    start.to_path_buf()
}

fn env_flag(value: Option<&String>, default: bool) -> bool {
    let Some(raw) = value else {
        return default;
    };

    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => default,
    }
}
