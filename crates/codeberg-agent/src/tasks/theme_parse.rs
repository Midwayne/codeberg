//! Bounded JSON object extraction for theme generation replies.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::tasks::TaskError;

const MAX_STARTS: usize = 64;

static FENCED_JSON_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)```(?:json)?\s*(.*?)```").expect("fence regex must compile")
});

/// Extracts the first JSON object containing a `"palette"` key from a model reply.
///
/// A fenced block takes precedence over surrounding prose, and scanning is bounded
/// to `MAX_STARTS` candidate braces to avoid pathological backtracking.
pub fn theme_from_reply(text: &str) -> Result<Value, TaskError> {
    if let Some(fenced) = FENCED_JSON_RE
        .captures(text)
        .and_then(|caps| caps.get(1).map(|m| m.as_str()))
    {
        if let Some(value) = first_object(fenced) {
            return Ok(value);
        }
    }

    first_object(text).ok_or(TaskError::InvalidThemeReply)
}

fn first_object(text: &str) -> Option<Value> {
    let mut offset = 0usize;
    let mut tried = 0usize;

    while tried < MAX_STARTS {
        let rel = text[offset..].find('{')?;
        let start = offset + rel;
        tried += 1;

        if let Some(end) = balanced_end(text, start) {
            if let Ok(value) = serde_json::from_str::<Value>(&text[start..=end]) {
                if value
                    .as_object()
                    .is_some_and(|obj| obj.contains_key("palette"))
                {
                    return Some(value);
                }
            }
        }

        offset = start + 1;
    }

    None
}

fn balanced_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut index = start;

    while index < bytes.len() {
        let byte = bytes[index];

        if quoted {
            if byte == b'\\' {
                index += 2;
                continue;
            }

            if byte == b'"' {
                quoted = false;
            }
        } else if byte == b'"' {
            quoted = true;
        } else if byte == b'{' {
            depth += 1;
        } else if byte == b'}' {
            depth = depth.saturating_sub(1);

            if depth == 0 {
                return Some(index);
            }
        }

        index += 1;
    }

    None
}
