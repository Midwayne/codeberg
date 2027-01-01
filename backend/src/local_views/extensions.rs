//! Skill discovery, preview, and MCP configuration inspection with zero process spawns.

mod mcp_builtin;
mod mcp_config;
mod mcp_parse;
mod skill_parse;
mod skill_preview;
mod skill_walk;

use super::{LocalViewError, LocalViewResult};
use mcp_config::{load_mcp_listing, McpListing};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

pub use mcp_config::McpEntry;
pub use skill_parse::{parse_skill_document, ParsedSkill};
pub use skill_preview::{preview_skill_files, SkillFilePreview};
pub use skill_walk::{discover_skill_paths, discover_skills, SkillEntry};

/// Inputs for discovering skills and MCP servers without reading process-global state.
#[derive(Debug, Clone)]
pub struct ExtensionsQuery {
    pub user_home: PathBuf,
    pub codeberg_home: PathBuf,
    pub project_home: Option<PathBuf>,
    pub indexed_roots: Vec<PathBuf>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
}

/// Wire contract matching `GET /api/extensions`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsListing {
    pub mcp_enabled: bool,
    pub mcps: Vec<McpEntry>,
    pub skills: Vec<SkillEntry>,
    pub warnings: Vec<String>,
}

/// List configured MCP servers and discovered skills in exact precedence order.
pub fn list_extensions(
    query: &ExtensionsQuery,
    cancel: Option<&AtomicBool>,
) -> LocalViewResult<ExtensionsListing> {
    check_cancelled(cancel)?;

    let McpListing {
        enabled: mcp_enabled,
        entries: mcps,
        warnings,
    } = load_mcp_listing(query, cancel)?;

    let skills = discover_skills(query, true, cancel)?;

    Ok(ExtensionsListing {
        mcp_enabled,
        mcps,
        skills,
        warnings,
    })
}

pub(super) fn check_cancelled(cancel: Option<&AtomicBool>) -> LocalViewResult<()> {
    if cancel.is_some_and(|flag| flag.load(AtomicOrdering::Relaxed)) {
        return Err(LocalViewError::cancelled());
    }

    Ok(())
}
