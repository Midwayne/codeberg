//! Dynamic prompt sections for connected MCP servers and installed skills.

use codeberg_mcp::{McpServerReport, McpServerStatus};
use serde::{Deserialize, Serialize};

pub use crate::prompts::clock::{clock_context, join_context_blocks, local_clock_context};
use crate::prompts::database::{database_instructions, offers_database};

const MAX_MCP_TOOLS_LISTED: usize = 40;
const MAX_SKILLS_LISTED: usize = 30;
const MAX_SKILL_DESCRIPTION: usize = 280;

/// Summary of an installed skill surfaced in the dynamic system block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
    pub file: String,
}

/// One tool entry listed for a connected MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpPromptTool {
    pub name: String,
    pub callable: String,
}

/// MCP server metadata rendered into the dynamic prompt section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpPromptServer {
    pub name: String,
    pub status: McpServerStatus,
    #[serde(default)]
    pub tools: Vec<McpPromptTool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_dir: Option<String>,
}

impl From<&McpServerReport> for McpPromptServer {
    fn from(report: &McpServerReport) -> Self {
        Self {
            name: report.name.clone(),
            status: report.status.clone(),
            tools: Vec::new(),
            catalog_dir: None,
        }
    }
}

/// Inputs for building the changing (post-breakpoint) prompt sections.
#[derive(Debug, Clone, Default)]
pub struct DynamicPromptOptions<'a> {
    pub mcp: &'a [McpPromptServer],
    pub skills: &'a [SkillSummary],
    pub context_root: Option<&'a str>,
    pub custom: bool,
}

/// Formats connected/unavailable MCP servers and installed skills.
pub fn dynamic_prompt_lines(opts: &DynamicPromptOptions<'_>) -> Vec<String> {
    let mut lines = mcp_lines(opts);
    lines.extend(skill_lines(opts));
    lines
}

fn mcp_lines(opts: &DynamicPromptOptions<'_>) -> Vec<String> {
    if opts.mcp.is_empty() {
        return Vec::new();
    }

    let mut lines = vec![
        String::new(),
        "MCP tools:".to_owned(),
        "Only server and tool names are listed here. Each connected server has a folder of JSON files (one tool per file) holding the description and argument schema. Call load_mcp_tools with the callable names you will use; those tools join the tool list on the next step. Read a tool JSON file before calling it when you are unsure of its arguments. Prefer local code-search tools for questions about this repository.".to_owned(),
        "If a server is unavailable, say so and include the error. When the error is an authentication failure, tell the user to re-authenticate. Do not pretend that server was never configured.".to_owned(),
    ];

    for server in opts.mcp {
        if let Some(line) = format_mcp_server(server) {
            lines.push(line);
        }
    }

    if !opts.custom && offers_database(opts.mcp) {
        lines.push(database_instructions());
    }

    lines
}

fn skill_lines(opts: &DynamicPromptOptions<'_>) -> Vec<String> {
    if opts.skills.is_empty() {
        return Vec::new();
    }

    let mut lines = vec![
        String::new(),
        "Agent skills:".to_owned(),
        "Only the name and description are included here. Read the SKILL.md, and any files beside it, with context_read before following a skill.".to_owned(),
    ];

    for skill in opts.skills.iter().take(MAX_SKILLS_LISTED) {
        lines.push(format!(
            "- {}: {} File: {}",
            skill.name,
            clip(&skill.description, MAX_SKILL_DESCRIPTION),
            skill.file
        ));
    }

    if opts.skills.len() > MAX_SKILLS_LISTED {
        if let Some(root) = opts.context_root {
            lines.push(format!(
                "{} more skills are listed in `{root}/skills/INDEX.md`.",
                opts.skills.len() - MAX_SKILLS_LISTED
            ));
        }
    }

    lines
}

fn format_mcp_server(server: &McpPromptServer) -> Option<String> {
    match &server.status {
        McpServerStatus::Unavailable { error } => {
            let detail = if error.trim().is_empty() {
                String::new()
            } else {
                format!(" ({})", clip(error, 240))
            };
            let status = server
                .catalog_dir
                .as_deref()
                .map_or_else(String::new, |dir| {
                    format!(" Status file: {dir}/STATUS.txt.")
                });

            Some(format!("- {}: unavailable{detail}.{status}", server.name))
        }
        McpServerStatus::Connected { tool_count } => {
            let listed = &server.tools[..server.tools.len().min(MAX_MCP_TOOLS_LISTED)];
            let names = if listed.is_empty() {
                if *tool_count == 0 {
                    "no tools".to_owned()
                } else {
                    format!("{tool_count} tool(s)")
                }
            } else {
                listed
                    .iter()
                    .map(|entry| format!("{} ({})", entry.name, entry.callable))
                    .collect::<Vec<_>>()
                    .join(", ")
            };

            let extra = if server.tools.len() > listed.len() {
                format!(
                    ", and {} more (list the server folder)",
                    server.tools.len() - listed.len()
                )
            } else {
                String::new()
            };

            let folder = server
                .catalog_dir
                .as_deref()
                .map_or_else(String::new, |dir| format!(" Folder: {dir}."));

            Some(format!(
                "- {}: connected. Tools: {names}{extra}.{folder}",
                server.name
            ))
        }
        McpServerStatus::Disabled | McpServerStatus::Closed => None,
    }
}

fn clip(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let len = flat.chars().count();

    if len <= max {
        return flat;
    }

    let prefix: String = flat.chars().take(max.saturating_sub(1)).collect();
    format!("{prefix}…")
}
