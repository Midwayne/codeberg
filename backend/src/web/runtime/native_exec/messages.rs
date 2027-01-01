//! Prompt hook rewriting, Knowledge recall injection, and system prompt assembly.

use std::path::{Path, PathBuf};

use codeberg_agent::hooks::{apply_prompt_hooks_to_messages, default_prompt_hooks};
use codeberg_agent::prompts::{
    agent_system_sections, AgentSystemPromptOptions, McpPromptServer, RecallOptions,
};
use codeberg_learning::knowledge::{
    capture_repositories, format_knowledge_context, format_knowledge_index, search_knowledge,
    CodebaseStudyService, KnowledgeStore,
};
use codeberg_learning::read_settings;
use codeberg_llm::{ContentBlock, Message, Role};
use serde_json::Value;

use super::messages_convert::{convert_messages, to_hook_messages};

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
    pub project_roots: &'a [PathBuf],
    pub context_root: Option<&'a str>,
    pub mcp_servers: &'a [McpPromptServer],
    pub web_enabled: bool,
    pub web_search_enabled: bool,
    pub has_vectors: bool,
    pub has_decisions: bool,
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

    let (recall, knowledge_extra) =
        load_knowledge_context(prompt_ctx.learning_dir, prompt_ctx.project_roots, &query).await;

    let sections = agent_system_sections(&AgentSystemPromptOptions {
        learning: recall,
        web_enabled: prompt_ctx.web_enabled,
        web_search_enabled: prompt_ctx.web_search_enabled,
        vectors: prompt_ctx.has_vectors,
        mcp: prompt_ctx.mcp_servers,
        context_root: prompt_ctx.context_root,
        decisions: prompt_ctx.has_decisions,
        ..AgentSystemPromptOptions::default()
    });

    let mut dynamic_system = sections.dynamic;

    if !knowledge_extra.is_empty() {
        if !dynamic_system.is_empty() {
            dynamic_system.push_str("\n\n");
        }

        dynamic_system.push_str(&knowledge_extra);
    }

    PreparedTurn {
        messages,
        stable_system: sections.stable,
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
    let Ok(settings) = read_settings(learning_dir) else {
        return (RecallOptions::NONE, String::new());
    };

    let recall = RecallOptions {
        knowledge: settings.enabled && settings.knowledge && settings.knowledge_recall,
        history: settings.enabled && settings.history,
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
