//! Types, `PromptHook` trait, and slash-command parser matching `agent/src/core/hooks/types.ts`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One part inside a user or assistant message inspected by prompt hooks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum HookPart {
    Text { text: String },
    Other { value: Value },
}

/// Minimal message representation passed to prompt hooks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookMessage {
    pub role: String,
    pub parts: Vec<HookPart>,
}

impl HookMessage {
    /// Build a plain-text user message.
    pub fn user_text(text: impl Into<String>) -> Self {
        Self {
            role: "user".to_owned(),
            parts: vec![HookPart::Text { text: text.into() }],
        }
    }

    /// Return concatenated text from all text parts in this message.
    pub fn text(&self) -> String {
        let mut out = String::new();

        for part in &self.parts {
            if let HookPart::Text { text } = part {
                out.push_str(text);
            }
        }

        out
    }
}

/// Input handed to `PromptHook::rewrite`.
pub struct PromptHookInput<'a> {
    pub text: &'a str,
    pub messages: &'a [HookMessage],
}

/// UI-facing slash-command metadata matching `/api/commands` in `models_api.rs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCommand {
    pub trigger: String,
    pub title: String,
    pub summary: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arg_hint: Option<String>,
}

/// Parsed leading slash command and its trimmed remainder (preserving internal newlines).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSlashCommand {
    pub trigger: String,
    pub args: String,
}

/// Extension trait for slash-command prompt rewriters.
pub trait PromptHook: Send + Sync {
    /// Stable hook name (for example, `"enhance"`, `"dumb"`, `"solo"`).
    fn name(&self) -> &'static str;

    /// Command metadata surfaced in autocomplete and `/api/commands`.
    fn command(&self) -> PromptCommand;

    /// Rewrite the user's message if this hook matches; return `None` to leave unchanged.
    fn rewrite(&self, input: &PromptHookInput<'_>) -> Option<String>;
}

/// Parse a leading `/command [args]` token from user input (case-insensitive trigger).
pub fn parse_slash_command(input: &str) -> Option<ParsedSlashCommand> {
    let trimmed = input.trim();

    if !trimmed.starts_with('/') {
        return None;
    }

    let split_at = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    let trigger = &trimmed[..split_at];

    if trigger.len() < 2
        || !trigger[1..]
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return None;
    }

    let args = trimmed[split_at..].trim().to_owned();

    Some(ParsedSlashCommand {
        trigger: trigger.to_ascii_lowercase(),
        args,
    })
}
