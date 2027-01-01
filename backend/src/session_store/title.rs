//! Session title derivation, question transcript extraction, and text helpers.
use serde_json::Value;

const TITLE_CHARS: usize = 60;
const TITLE_QUESTION_CHARS: usize = 300;

pub(crate) fn conversational_text(message: &Value) -> String {
    let role = message.get("role").and_then(Value::as_str);
    if !matches!(role, Some("user" | "assistant")) {
        return String::new();
    }

    message_text(message)
}

pub(crate) fn title_from_messages(messages: &[Value]) -> String {
    let first_text = user_questions(messages)
        .first()
        .map(|message| message_text(message))
        .unwrap_or_default();

    title_from_text(&first_text, "New chat")
}

pub(crate) fn title_transcript(messages: &[Value]) -> String {
    user_questions(messages)
        .into_iter()
        .map(|message| {
            let collapsed = message_text(message)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");

            slice_utf16(&collapsed, TITLE_QUESTION_CHARS)
        })
        .filter(|text| !text.is_empty())
        .map(|text| format!("- {text}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_scheduled_follow_up(message: &Value) -> bool {
    if message.get("role").and_then(Value::as_str) != Some("user") {
        return false;
    }

    let Some(origin) = message
        .get("metadata")
        .and_then(|meta| meta.get("codeberg"))
    else {
        return false;
    };

    origin.get("kind").and_then(Value::as_str) == Some("scheduled-follow-up")
        && origin
            .get("scheduleId")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty())
}

fn user_questions(messages: &[Value]) -> Vec<&Value> {
    messages
        .iter()
        .filter(|message| {
            message.get("role").and_then(Value::as_str) == Some("user")
                && !is_scheduled_follow_up(message)
        })
        .collect()
}

fn message_text(message: &Value) -> String {
    let Some(parts) = message.get("parts").and_then(Value::as_array) else {
        return String::new();
    };

    parts
        .iter()
        .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

fn title_from_text(text: &str, empty: &str) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return empty.to_owned();
    }

    if clean.encode_utf16().count() > TITLE_CHARS {
        format!("{}…", slice_utf16(&clean, TITLE_CHARS - 1))
    } else {
        clean
    }
}

fn slice_utf16(text: &str, max_units: usize) -> String {
    let mut units = 0;
    let mut out = String::new();

    for ch in text.chars() {
        let width = ch.len_utf16();
        if units + width > max_units {
            break;
        }
        units += width;
        out.push(ch);
    }

    out
}
