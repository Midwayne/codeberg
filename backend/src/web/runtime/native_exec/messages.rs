//! Prompt hook rewriting, Knowledge recall injection, and system prompt assembly.

use std::path::{Path, PathBuf};

use codeberg_agent::hooks::{apply_prompt_hooks_to_messages, default_prompt_hooks};
use codeberg_agent::prompts::{
    agent_system_sections, format_repository_context, join_context_blocks, local_clock_context,
    AgentSystemPromptOptions, McpPromptServer, RecallOptions, RepositoryEntry, SkillSummary,
};
use codeberg_agent::tools::codebase::MAX_BATCH_TOOL_CALLS;
use codeberg_learning::knowledge::{
    capture_repositories, format_knowledge_context, format_knowledge_index, search_knowledge,
    CodebaseStudyService, KnowledgeStore,
};
use codeberg_learning::learning::learning_enabled_from_env;
use codeberg_learning::read_settings;
use codeberg_llm::{ContentBlock, Message, Role};
use serde_json::Value;

use super::messages_convert::{convert_messages, to_hook_messages};
use super::prompt_families::append_tool_family_instructions;
use super::tools::any_knowledge_category_enabled;

const MAX_RECALLED_KNOWLEDGE: usize = 5;

/// Converted model history and split system prompt sections for one native turn.
pub(crate) struct PreparedTurn {
    pub messages: Vec<Message>,
    pub stable_system: String,
    pub dynamic_system: String,
    pub recall: RecallOptions,
}

pub(crate) struct PromptContext<'a> {
    pub learning_dir: &'a Path,
    pub keyed_roots: &'a [(String, PathBuf)],
    pub context_root: Option<&'a str>,
    pub mcp_servers: &'a [McpPromptServer],
    pub skills: &'a [SkillSummary],
    pub tool_names: &'a [String],
    pub web_enabled: bool,
    pub web_search_enabled: bool,
    pub has_vectors: bool,
    pub has_decisions: bool,
    pub has_batch: bool,
    pub light: bool,
    pub diagrams: bool,
    pub custom_instructions: Option<&'a str>,
}

/// Returns whether the newest user message asked for a diagram (`metadata.codeberg.diagram`).
pub(crate) fn diagram_requested(messages: &[Value]) -> bool {
    messages
        .iter()
        .rev()
        .find(|msg| msg.get("role").and_then(Value::as_str) == Some("user"))
        .and_then(|msg| msg.pointer("/metadata/codeberg/diagram"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// Converts stored `UIMessage` JSON objects, applies prompt hooks, and injects fresh Knowledge.
pub(crate) async fn prepare_turn_messages(
    raw_messages: &[Value],
    prompt_ctx: &PromptContext<'_>,
) -> PreparedTurn {
    let hook_messages = to_hook_messages(raw_messages);
    let hooks = default_prompt_hooks();
    let rewritten = apply_prompt_hooks_to_messages(&hook_messages, &hooks);
    let messages = convert_messages(raw_messages, &rewritten);
    let query = last_user_text(&messages);
    let project_roots: Vec<PathBuf> = prompt_ctx
        .keyed_roots
        .iter()
        .map(|(_, p)| p.clone())
        .collect();

    let (raw_recall, knowledge_extra) =
        load_knowledge_context(prompt_ctx.learning_dir, &project_roots, &query).await;

    let recall = RecallOptions {
        knowledge: raw_recall.knowledge
            && prompt_ctx
                .tool_names
                .iter()
                .any(|t| t == "search_knowledge"),
        history: raw_recall.history && prompt_ctx.tool_names.iter().any(|t| t == "search_learning"),
    };

    let sections = agent_system_sections(&AgentSystemPromptOptions {
        learning: recall,
        web_enabled: prompt_ctx.web_enabled,
        web_search_enabled: prompt_ctx.web_search_enabled,
        vectors: prompt_ctx.has_vectors,
        mcp: prompt_ctx.mcp_servers,
        skills: prompt_ctx.skills,
        context_root: prompt_ctx.context_root,
        batch_max_calls: prompt_ctx.has_batch.then_some(MAX_BATCH_TOOL_CALLS),
        light: prompt_ctx.light,
        decisions: prompt_ctx.has_decisions,
        interactive_answers: !prompt_ctx.diagrams,
        custom_instructions: prompt_ctx.custom_instructions,
    });

    let mut stable_system = sections.stable;
    append_tool_family_instructions(&mut stable_system, prompt_ctx.tool_names);

    let repo_entries: Vec<RepositoryEntry> = prompt_ctx
        .keyed_roots
        .iter()
        .map(|(key, root)| RepositoryEntry {
            key: key.clone(),
            root: root.display().to_string(),
        })
        .collect();

    let dynamic_system = join_context_blocks(&[
        Some(local_clock_context()),
        format_repository_context(&repo_entries),
        (!sections.dynamic.is_empty()).then_some(sections.dynamic),
        (!knowledge_extra.is_empty()).then_some(knowledge_extra),
    ]);

    PreparedTurn {
        messages,
        stable_system,
        dynamic_system,
        recall,
    }
}

fn last_user_text(messages: &[Message]) -> String {
    messages
        .iter()
        .rev()
        .find(|msg| msg.role == Role::User)
        .map(|msg| {
            msg.content
                .iter()
                .filter_map(|block| match block {
                    ContentBlock::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

async fn load_knowledge_context(
    learning_dir: &Path,
    project_roots: &[PathBuf],
    query: &str,
) -> (RecallOptions, String) {
    if !learning_enabled_from_env() {
        return (RecallOptions::NONE, String::new());
    }

    let Ok(settings) = read_settings(learning_dir) else {
        return (RecallOptions::NONE, String::new());
    };

    let recall = RecallOptions {
        knowledge: settings.enabled
            && settings.knowledge
            && settings.knowledge_recall
            && any_knowledge_category_enabled(&settings),
        history: settings.enabled && settings.history && settings.history_recall,
    };

    let mut sections = Vec::new();

    if recall.knowledge {
        let store = KnowledgeStore::new(learning_dir);
        let repos = capture_repositories(project_roots).await;

        if let Ok(all) = store.list() {
            let index = format_knowledge_index(&all, &settings);

            if !index.is_empty() {
                sections.push(index);
            }
        }

        if !query.trim().is_empty() {
            if let Ok(hits) = search_knowledge(
                &store,
                &repos,
                query,
                MAX_RECALLED_KNOWLEDGE,
                &settings,
                false,
            )
            .await
            {
                let ctx = format_knowledge_context(&hits);

                if !ctx.is_empty() {
                    sections.push(ctx);
                }
            }
        }
    }

    if settings.enabled && settings.codebase_learnings {
        let study = CodebaseStudyService::new(learning_dir, project_roots.to_vec(), None);

        if let Ok(notes) = study.context() {
            if !notes.is_empty() {
                sections.push(notes);
            }
        }
    }

    (recall, sections.join("\n\n"))
}
