//! Runtime hook application and slash-command catalog helpers.

use super::types::{HookMessage, HookPart, PromptCommand, PromptHook, PromptHookInput};

/// Return command metadata for autocomplete and `/api/commands`.
pub fn prompt_command_catalog(hooks: &[Box<dyn PromptHook>]) -> Vec<PromptCommand> {
    hooks.iter().map(|hook| hook.command()).collect()
}

/// Apply the first matching prompt hook to the last user message while preserving non-text parts.
pub fn apply_prompt_hooks_to_messages(
    messages: &[HookMessage],
    hooks: &[Box<dyn PromptHook>],
) -> Vec<HookMessage> {
    if hooks.is_empty() {
        return messages.to_vec();
    }

    let Some(index) = messages.iter().rposition(|msg| msg.role == "user") else {
        return messages.to_vec();
    };

    let current = &messages[index];
    let text = current.text();
    let input = PromptHookInput {
        text: &text,
        messages,
    };

    let Some(rewritten) = hooks.iter().find_map(|hook| hook.rewrite(&input)) else {
        return messages.to_vec();
    };

    if rewritten.is_empty() || rewritten == text {
        return messages.to_vec();
    }

    let mut next_parts = vec![HookPart::Text { text: rewritten }];

    for part in &current.parts {
        if !matches!(part, HookPart::Text { .. }) {
            next_parts.push(part.clone());
        }
    }

    let mut next = messages.to_vec();
    next[index] = HookMessage {
        role: current.role.clone(),
        parts: next_parts,
    };

    next
}

/// Convenience helper rewriting a single user prompt text string.
pub fn apply_prompt_hooks_to_text(text: &str, hooks: &[Box<dyn PromptHook>]) -> String {
    let messages = [HookMessage::user_text(text)];
    let rewritten = apply_prompt_hooks_to_messages(&messages, hooks);

    rewritten
        .last()
        .map(HookMessage::text)
        .unwrap_or_else(|| text.to_owned())
}
