//! Turn planning logic matching `agent/src/providers/demo/script.ts`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::json;

use crate::demo_answer::{demo_answer, demo_failure, title_from_text};
use crate::demo_prompts::{CHAT_TITLE_SYSTEM, EXTRACTION_SYSTEM};
use crate::types::{ContentBlock, FinishReason, ModelRequest, Role};

const DEMO_TOOL: &str = "grep";
const FALLBACK_KEYWORD: &str = "chunk";
const THINK_BEATS: u64 = 75;
const LONG_THINK_BEATS: u64 = 500;
const LEARNING_BEATS: u64 = 250;
const NO_KNOWLEDGE: &str = r#"{"action":"none","reason":"The demo agent has nothing to learn."}"#;

static CALL_SEQ: AtomicU64 = AtomicU64::new(1);
static FAIL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bfail\b").expect("fail regex must compile"));
static PLAIN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bplain\b").expect("plain regex must compile"));
static THINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bthink\b").expect("think regex must compile"));
static WORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z_][A-Za-z0-9_]{3,}").expect("keyword regex must compile"));

/// Planned scripted turn for a single demo request.
pub(crate) enum DemoTurn {
    Content {
        blocks: Vec<ContentBlock>,
        finish: FinishReason,
        think_beats: u64,
    },
    Error(String),
}

/// Chooses the scripted response solely from the incoming request.
pub(crate) fn plan_turn(req: &ModelRequest) -> DemoTurn {
    let question = last_user_text(req);

    if is_title_request(req) {
        let newest = question.lines().next_back().unwrap_or("");
        let stripped = newest.strip_prefix("- ").unwrap_or(newest);
        let title = title_from_text(stripped, "Demo chat");
        return text_turn(format!("<title>{title}</title>"), 0);
    }

    if is_learning_request(req) {
        return text_turn(NO_KNOWLEDGE.to_owned(), LEARNING_BEATS);
    }

    if FAIL_RE.is_match(&question) {
        return DemoTurn::Error(demo_failure().to_owned());
    }

    if let Some(output) = last_tool_output(req) {
        return answer_turn(&question, Some(&output));
    }

    let can_search = req.tools.iter().any(|tool| tool.name == DEMO_TOOL);

    if !can_search || PLAIN_RE.is_match(&question) {
        return answer_turn(&question, None);
    }

    search_turn(&question)
}

fn search_turn(question: &str) -> DemoTurn {
    let pattern = longest_keyword(question);
    let seq = CALL_SEQ.fetch_add(1, Ordering::Relaxed);

    let blocks = vec![
        ContentBlock::Reasoning {
            text: format!(
                "The user asked about \"{pattern}\". I'll grep the project before answering."
            ),
            signature: None,
        },
        ContentBlock::Text {
            text: format!("Searching the project for `{pattern}`."),
        },
        ContentBlock::ToolCall {
            id: format!("demo-{seq:x}"),
            name: DEMO_TOOL.to_owned(),
            arguments: json!({
                "pattern": pattern,
                "literal": true,
                "limit": 5,
            }),
            thought_signatures: Vec::new(),
        },
    ];

    DemoTurn::Content {
        blocks,
        finish: FinishReason::ToolCalls,
        think_beats: think_beats(question),
    }
}

fn answer_turn(question: &str, tool_output: Option<&str>) -> DemoTurn {
    let blocks = vec![
        ContentBlock::Reasoning {
            text: "Writing a sample answer that covers the common markdown parts.".to_owned(),
            signature: None,
        },
        ContentBlock::Text {
            text: demo_answer(question, tool_output),
        },
    ];

    DemoTurn::Content {
        blocks,
        finish: FinishReason::Stop,
        think_beats: think_beats(question),
    }
}

fn text_turn(text: String, beats: u64) -> DemoTurn {
    DemoTurn::Content {
        blocks: vec![ContentBlock::Text { text }],
        finish: FinishReason::Stop,
        think_beats: beats,
    }
}

fn is_title_request(req: &ModelRequest) -> bool {
    req.system
        .iter()
        .any(|block| block.text == CHAT_TITLE_SYSTEM)
}

fn is_learning_request(req: &ModelRequest) -> bool {
    req.system
        .iter()
        .any(|block| block.text.starts_with(EXTRACTION_SYSTEM))
}

fn last_user_text(req: &ModelRequest) -> String {
    let Some(user) = req.messages.iter().rev().find(|msg| msg.role == Role::User) else {
        return String::new();
    };

    user.content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned()
}

fn last_tool_output(req: &ModelRequest) -> Option<String> {
    let last = req.messages.last()?;

    if last.role != Role::Tool {
        return None;
    }

    last.content.iter().find_map(|block| match block {
        ContentBlock::ToolResult { content, .. } => Some(content.to_string()),
        _ => None,
    })
}

fn longest_keyword(question: &str) -> String {
    let best = WORD_RE
        .find_iter(question)
        .map(|m| m.as_str())
        .fold("", |longest, word| {
            if word.len() > longest.len() {
                word
            } else {
                longest
            }
        });

    if best.is_empty() {
        FALLBACK_KEYWORD.to_owned()
    } else {
        best.to_owned()
    }
}

fn think_beats(question: &str) -> u64 {
    if THINK_RE.is_match(question) {
        LONG_THINK_BEATS
    } else {
        THINK_BEATS
    }
}
