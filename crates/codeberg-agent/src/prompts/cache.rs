//! Prompt-cache breakpoint helpers matching `agent/src/core/cache.ts`.

use codeberg_llm::{CacheControl, Message, Role, SystemBlock};

use crate::budget::{CacheStrategy, ModelProfile};

/// OpenAI-compatible prefix-cache routing hints derived from the stable prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenAiCacheOptions {
    pub prompt_cache_key: String,
    pub prompt_cache_retention: &'static str,
}

/// Computes an FNV-1a base36 key over the cacheable prefix (matching `cache.ts`).
pub fn stable_cache_key(system: &str, tool_names: &[&str]) -> String {
    let mut joined = String::from(system);

    for name in tool_names {
        joined.push('|');
        joined.push_str(name);
    }

    let mut hash: u32 = 2_166_136_261;

    for unit in joined.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16_777_619);
    }

    to_base36(hash)
}

/// Builds system blocks with Anthropic `ephemeral_1h` caching on the stable block.
///
/// Changing `context` sits in a second block after the breakpoint so updates
/// re-bill only that tail block while the stable prefix stays cached.
pub fn cached_instructions(
    system: &str,
    profile: &ModelProfile,
    context: &str,
) -> Vec<SystemBlock> {
    if profile.cache != CacheStrategy::Anthropic {
        let combined = if context.is_empty() {
            system.to_owned()
        } else {
            format!("{system}\n{context}")
        };

        return vec![SystemBlock::new(combined)];
    }

    let mut blocks = vec![SystemBlock::new(system).with_cache_control(CacheControl::Ephemeral1h)];

    if !context.is_empty() {
        blocks.push(SystemBlock::new(context));
    }

    blocks
}

/// Returns OpenAI cache-key metadata when `profile.cache == CacheStrategy::Openai`.
pub fn request_cache_options(
    system: &str,
    tool_names: &[&str],
    profile: &ModelProfile,
) -> Option<OpenAiCacheOptions> {
    if profile.cache != CacheStrategy::Openai {
        return None;
    }

    Some(OpenAiCacheOptions {
        prompt_cache_key: format!("codeberg-{}", stable_cache_key(system, tool_names)),
        prompt_cache_retention: "24h",
    })
}

/// Applies Anthropic's two rolling ephemeral cache breakpoints to the transcript tail.
///
/// Clears stale breakpoints from earlier steps so at most two transcript breakpoints
/// plus the system breakpoint (3 of Anthropic's 4) are set on every request.
pub fn with_conversation_cache(messages: &[Message], profile: &ModelProfile) -> Vec<Message> {
    if profile.cache != CacheStrategy::Anthropic || messages.is_empty() {
        return messages.to_vec();
    }

    let (first, second) = tail_breakpoints(messages);

    messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let mut next = message.clone();

            if first == Some(index) || second == Some(index) {
                next.cache_control = Some(CacheControl::Ephemeral);
            } else {
                next.cache_control = None;
            }

            next
        })
        .collect()
}

fn tail_breakpoints(messages: &[Message]) -> (Option<usize>, Option<usize>) {
    let last = messages.len() - 1;
    let last_assistant = messages
        .iter()
        .rposition(|message| message.role == Role::Assistant);
    let previous_step = last_assistant.and_then(|idx| idx.checked_sub(1));

    (Some(last), previous_step.filter(|idx| *idx != last))
}

fn to_base36(mut value: u32) -> String {
    if value == 0 {
        return "0".to_owned();
    }

    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = Vec::new();

    while value > 0 {
        buf.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }

    buf.reverse();
    String::from_utf8(buf).expect("base36 digits are ASCII")
}
