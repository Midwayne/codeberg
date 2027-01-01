//! Deterministic system prompt assembly and prompt-cache breakpoint helpers.

pub mod cache;
pub mod chat_title;
pub mod clock;
pub mod database;
pub mod dynamic;
pub mod guidance;
pub mod history_summary;
pub mod instructions;
pub mod interactive_answers;
pub mod reminder;
pub mod repositories;

pub use cache::{
    cached_instructions, request_cache_options, stable_cache_key, with_conversation_cache,
    OpenAiCacheOptions,
};
pub use chat_title::CHAT_TITLE_SYSTEM;
pub use clock::resolve_local_time_zone;
pub use database::{
    database_instructions, offers_database, DATABASE_INSTRUCTIONS, DATABASE_QUERY_EXAMPLES,
    DBMCP_SERVER_NAME,
};
pub use dynamic::{
    clock_context, dynamic_prompt_lines, join_context_blocks, local_clock_context,
    DynamicPromptOptions, McpPromptServer, McpPromptTool, SkillSummary,
};
pub use guidance::{AGENT_GUIDANCE, DATA_SOURCE_EXAMPLE, DECISION_INSTRUCTIONS, LIGHT_EXAMPLES};
pub use history_summary::HISTORY_SUMMARY_SYSTEM;
pub use instructions::{
    batch_instructions, dynamic_context_instructions, strategy_instructions, tool_instructions,
    web_instructions,
};
pub use interactive_answers::INTERACTIVE_ANSWERS;
pub use reminder::{with_tier_reminder, TIER_REMINDER};
pub use repositories::{
    format_repository_context, repository_context, RepositoryEntry, REPOSITORIES_TIMEOUT,
};

/// Recall flags enabling prior knowledge and/or learning history instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecallOptions {
    pub knowledge: bool,
    pub history: bool,
}

impl RecallOptions {
    pub const ALL: Self = Self {
        knowledge: true,
        history: true,
    };

    pub const NONE: Self = Self {
        knowledge: false,
        history: false,
    };
}

impl Default for RecallOptions {
    fn default() -> Self {
        Self::ALL
    }
}

/// Configuration driving deterministic system prompt assembly.
#[derive(Debug, Clone)]
pub struct AgentSystemPromptOptions<'a> {
    pub learning: RecallOptions,
    pub web_enabled: bool,
    pub web_search_enabled: bool,
    pub vectors: bool,
    pub mcp: &'a [McpPromptServer],
    pub skills: &'a [SkillSummary],
    pub context_root: Option<&'a str>,
    pub batch_max_calls: Option<usize>,
    pub light: bool,
    pub decisions: bool,
    pub interactive_answers: bool,
    pub custom_instructions: Option<&'a str>,
}

impl Default for AgentSystemPromptOptions<'_> {
    fn default() -> Self {
        Self {
            learning: RecallOptions::ALL,
            web_enabled: false,
            web_search_enabled: false,
            vectors: true,
            mcp: &[],
            skills: &[],
            context_root: None,
            batch_max_calls: None,
            light: false,
            decisions: false,
            interactive_answers: false,
            custom_instructions: None,
        }
    }
}

/// Split system prompt keeping stable instructions ahead of changing context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSystemSections {
    pub stable: String,
    pub dynamic: String,
}

/// Builds the full base agent system prompt with all default capabilities enabled.
pub fn base_agent_system(learning: RecallOptions, vectors: bool) -> String {
    format!(
        "{}{}{}{}",
        tool_instructions(learning.knowledge, learning.history, vectors),
        strategy_instructions(learning.knowledge, learning.history),
        AGENT_GUIDANCE,
        DATA_SOURCE_EXAMPLE,
    )
}

/// Assembles the system prompt as one combined string.
pub fn agent_system_prompt(opts: &AgentSystemPromptOptions<'_>) -> String {
    let sections = agent_system_sections(opts);

    if sections.dynamic.is_empty() {
        sections.stable
    } else {
        format!("{}\n{}", sections.stable, sections.dynamic)
    }
}

/// Assembles the byte-stable and dynamic sections separately for prefix caching.
pub fn agent_system_sections(opts: &AgentSystemPromptOptions<'_>) -> AgentSystemSections {
    let base = match opts.custom_instructions {
        Some(custom) => custom.trim().to_owned(),
        None => {
            let built_in = base_agent_system(opts.learning, opts.vectors);

            if opts.light {
                format!("{built_in}\n\nExamples of well-formed short answers:\n{LIGHT_EXAMPLES}")
            } else {
                built_in
            }
        }
    };

    let mut lines = vec![base];

    if opts.decisions {
        for line in DECISION_INSTRUCTIONS {
            lines.push((*line).to_owned());
        }
    }

    if let Some(max_calls) = opts.batch_max_calls {
        lines.push(batch_instructions(max_calls));
    }

    if let Some(root) = opts.context_root {
        lines.extend(dynamic_context_instructions(root));
    }

    lines.extend(web_instructions(opts.web_enabled, opts.web_search_enabled));

    let mut stable = lines.join("\n");

    if opts.interactive_answers {
        stable.push_str(INTERACTIVE_ANSWERS);
    }

    let dynamic = dynamic_prompt_lines(&DynamicPromptOptions {
        mcp: opts.mcp,
        skills: opts.skills,
        context_root: opts.context_root,
        custom: opts.custom_instructions.is_some(),
    })
    .join("\n");

    AgentSystemSections { stable, dynamic }
}
