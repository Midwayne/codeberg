//! Pure title extraction, transcript building, and cleanup helpers matching `agent/src/core/title.ts`.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

const TITLE_CHARS: usize = 60;
const TITLE_QUESTION_CHARS: usize = 300;
const SHORT_QUESTION_WORDS: usize = 6;
const WRAPPERS: &[&str] = &["**", "*", "\"", "'", "`"];

static THINK_BLOCK_RES: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        Regex::new(r"(?is)<think>.*?</think>").expect("think block regex must compile"),
        Regex::new(r"(?is)<thinking>.*?</thinking>").expect("thinking block regex must compile"),
        Regex::new(r"(?is)<reasoning>.*?</reasoning>").expect("reasoning block regex must compile"),
    ]
});
static THINK_OPEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<(think|thinking|reasoning)>").expect("think open regex must compile")
});
static TITLE_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<title>(.*?)</title>").expect("title tag regex must compile")
});
static TITLE_ANY_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</?title>").expect("title any tag regex must compile"));
static HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^#+\s+").expect("heading regex must compile"));
static TITLE_LABEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(\*\*)?title\s*:\s*(\*\*)?\s*").expect("title label regex must compile")
});
static PREAMBLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(sure|okay|ok|certainly|of course|here(?:'s| is| are))\b")
        .expect("preamble regex must compile")
});
static WORD_TITLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\btitle\b").expect("word title regex must compile"));

/// User message excerpt passed to the title task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleMessage {
    pub role: String,
    pub text: String,
    #[serde(default)]
    pub scheduled_follow_up: bool,
}

/// Builds a compact session title from free-form text.
pub fn title_from_text(text: &str, empty: &str) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if clean.is_empty() {
        return empty.to_owned();
    }

    if clean.chars().count() <= TITLE_CHARS {
        return clean;
    }

    let prefix: String = clean.chars().take(TITLE_CHARS - 1).collect();
    format!("{prefix}…")
}

/// Builds the bulleted user-questions transcript sent to the title model.
pub fn title_transcript(messages: &[TitleMessage]) -> String {
    messages
        .iter()
        .filter(|message| message.role == "user" && !message.scheduled_follow_up)
        .map(|message| {
            let clean = message
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            clean.chars().take(TITLE_QUESTION_CHARS).collect::<String>()
        })
        .filter(|text| !text.is_empty())
        .map(|text| format!("- {text}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// True when the opening question already reads like a short sidebar title.
pub fn is_short_question(messages: &[TitleMessage]) -> bool {
    let Some(first) = messages
        .iter()
        .find(|message| message.role == "user" && !message.scheduled_follow_up)
    else {
        return false;
    };

    let trimmed = first.text.trim();

    if trimmed.is_empty() || trimmed.contains('\n') {
        return false;
    }

    trimmed.split_whitespace().count() <= SHORT_QUESTION_WORDS
        && trimmed.chars().count() <= TITLE_CHARS
}

/// Returns a cleaned title derived directly from the first short user question.
pub fn short_question_title(messages: &[TitleMessage]) -> String {
    let first_text = messages
        .iter()
        .find(|message| message.role == "user" && !message.scheduled_follow_up)
        .map_or("", |message| message.text.as_str());
    let base = title_from_text(first_text, "New chat");
    let stripped = strip_trailing_punctuation(&base);

    if stripped.is_empty() {
        base
    } else {
        stripped.to_owned()
    }
}

/// Extracts a clean sidebar title from a model reply.
pub fn title_from_reply(reply: &str) -> Option<String> {
    let mut visible = reply.to_owned();

    for re in THINK_BLOCK_RES.iter() {
        visible = re.replace_all(&visible, "").into_owned();
    }

    if THINK_OPEN_RE.is_match(&visible) {
        return None;
    }

    let tagged = TITLE_TAG_RE
        .captures_iter(&visible)
        .last()
        .and_then(|caps| caps.get(1).map(|m| m.as_str()));

    let lines: Vec<String> = match tagged {
        Some(inner) => vec![inner.split_whitespace().collect::<Vec<_>>().join(" ")],
        None => TITLE_ANY_TAG_RE
            .replace_all(&visible, "")
            .lines()
            .map(ToOwned::to_owned)
            .collect(),
    };

    let line = lines
        .iter()
        .map(|raw| clean_title_line(raw))
        .find(|text| !text.is_empty() && !is_preamble(text))?;
    let clean = strip_trailing_punctuation(&line);

    if clean.is_empty() {
        None
    } else {
        Some(title_from_text(clean, ""))
    }
}

fn strip_trailing_punctuation(text: &str) -> &str {
    text.trim_end_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '.' | '!' | '?' | ':' | ';' | ',')
    })
}

fn is_preamble(text: &str) -> bool {
    if text.ends_with(':') {
        return true;
    }

    PREAMBLE_RE.is_match(text)
        && (text.ends_with('.') || text.ends_with('!') || WORD_TITLE_RE.is_match(text))
}

fn clean_title_line(line: &str) -> String {
    let without_heading = HEADING_RE.replace(line.trim(), "");
    let unwrapped_heading = unwrap(&without_heading);
    let without_label = TITLE_LABEL_RE.replace(unwrapped_heading, "");

    unwrap(without_label.trim()).to_owned()
}

fn unwrap(mut text: &str) -> &str {
    loop {
        let matched = WRAPPERS.iter().find(|wrapper| {
            text.len() >= wrapper.len() * 2
                && text.starts_with(*wrapper)
                && text.ends_with(*wrapper)
        });

        let Some(wrapper) = matched else {
            return text;
        };

        text = text[wrapper.len()..text.len() - wrapper.len()].trim();
    }
}
