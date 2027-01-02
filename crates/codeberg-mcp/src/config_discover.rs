//! MCP config file discovery, git-root lookup, and layered file loading.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config_parse::{parse_mcp_json, ParseMcpJsonOptions};
use crate::types::{McpInterpolateContext, McpServerConfig, McpTransportConfig};

pub(crate) const MCP_FILE: &str = "mcp.json";

/// Injectable filesystem operations so config discovery and merging are unit-testable.
pub struct McpConfigIo<'a> {
    pub exists: &'a dyn Fn(&Path) -> bool,
    pub read_file: &'a dyn Fn(&Path) -> Option<String>,
}

impl Default for McpConfigIo<'_> {
    fn default() -> Self {
        Self {
            exists: &default_exists,
            read_file: &default_read_file,
        }
    }
}

fn default_exists(path: &Path) -> bool {
    path.exists()
}

fn default_read_file(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// Parses `CODEBERG_ROOTS` (newline-separated `key\tpath` entries) into root paths.
pub fn indexed_roots_from_env(env: &BTreeMap<String, String>) -> Vec<PathBuf> {
    let Some(raw) = env.get("CODEBERG_ROOTS").filter(|s| !s.trim().is_empty()) else {
        return Vec::new();
    };

    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| match line.split_once('\t') {
            Some((_, path)) => path.trim(),
            None => line,
        })
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Returns the nearest ancestor of `cwd` containing `.git`, or `cwd` itself.
pub fn find_git_root(cwd: &Path, exists: &dyn Fn(&Path) -> bool) -> PathBuf {
    let mut dir = cwd.to_path_buf();

    loop {
        if exists(&dir.join(".git")) {
            return dir;
        }

        let Some(parent) = dir.parent() else {
            return cwd.to_path_buf();
        };

        if parent == dir {
            return cwd.to_path_buf();
        }

        dir = parent.to_path_buf();
    }
}

/// Discovers existing `mcp.json` files in merge order (later overrides earlier).
///
/// Order: `<home>/mcp.json`, each root's `.cursor/mcp.json` and `.codeberg/mcp.json`,
/// then `extra` files (`CODEBERG_MCP_CONFIG`). When `roots` is empty, the git root of
/// `cwd` is used so nested subdirectories resolve the project config.
pub fn discover_mcp_config_paths(
    home: &Path,
    roots: &[PathBuf],
    cwd: &Path,
    extra: &[PathBuf],
    exists: &dyn Fn(&Path) -> bool,
) -> Vec<PathBuf> {
    let mut candidates = vec![home.join(MCP_FILE)];
    let fallback_root;
    let effective_roots: &[PathBuf] = if roots.is_empty() {
        fallback_root = [find_git_root(cwd, exists)];
        &fallback_root
    } else {
        roots
    };

    for root in effective_roots {
        candidates.push(root.join(".cursor").join(MCP_FILE));
        candidates.push(root.join(".codeberg").join(MCP_FILE));
    }

    candidates.extend(extra.iter().cloned());
    candidates.into_iter().filter(|path| exists(path)).collect()
}

pub(crate) struct MergeContext<'a> {
    pub env: &'a BTreeMap<String, String>,
    pub user_home: &'a Path,
    pub fallback_workspace: &'a Path,
    pub has_project_home: bool,
    pub read_file: &'a dyn Fn(&Path) -> Option<String>,
}

pub(crate) fn load_mcp_file(
    file: &Path,
    merge: &MergeContext<'_>,
    merged: &mut BTreeMap<String, McpServerConfig>,
    sources: &mut BTreeMap<String, PathBuf>,
    warnings: &mut Vec<String>,
) {
    let Some(text) = (merge.read_file)(file) else {
        warnings.push(format!("{}: not readable", file.display()));

        return;
    };

    let ctx = McpInterpolateContext {
        env: merge.env.clone(),
        workspace_folder: workspace_for_config(file, merge.fallback_workspace),
        user_home: merge.user_home.to_path_buf(),
    };

    let opts = ParseMcpJsonOptions {
        config_dir: file.parent(),
        read_file: Some(merge.read_file),
    };
    let parsed = parse_mcp_json(&text, &ctx, &opts);

    for warning in parsed.warnings {
        warnings.push(format!("{}: {warning}", file.display()));
    }

    for name in parsed.suppressed {
        merged.remove(&name);
        sources.remove(&name);
    }

    for mut server in parsed.servers {
        sources.insert(server.name.clone(), file.to_path_buf());

        if merge.has_project_home {
            if let McpTransportConfig::Stdio { cwd, .. } = &mut server.transport {
                if cwd.is_none() {
                    *cwd = Some(merge.fallback_workspace.to_path_buf());
                }
            }
        }

        merged.insert(server.name.clone(), server);
    }
}

fn workspace_for_config(config_path: &Path, fallback: &Path) -> PathBuf {
    let Some(dir) = config_path.parent() else {
        return fallback.to_path_buf();
    };

    let base = dir.file_name().and_then(|name| name.to_str());

    if matches!(base, Some(".cursor" | ".codeberg")) {
        if let Some(parent) = dir.parent() {
            return parent.to_path_buf();
        }
    }

    fallback.to_path_buf()
}
