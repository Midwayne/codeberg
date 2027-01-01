//! Scripted markdown answer and title helpers matching `agent/src/providers/demo/answer.ts`.

use std::sync::LazyLock;

use regex::Regex;

const QUOTE_CHARS: usize = 600;
const LONG_SECTIONS: usize = 12;
const TITLE_CHARS: usize = 60;

static LONG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\blong\b").expect("long regex must compile"));

/// Builds canned markdown covering headings, lists, a table, code block, and optional tool quote.
pub fn demo_answer(question: &str, tool_output: Option<&str>) -> String {
    let sections = if LONG_RE.is_match(question) {
        LONG_SECTIONS
    } else {
        1
    };

    let mut parts = vec![
        "## Demo answer".to_owned(),
        concat!(
            "This reply comes from the **demo agent**, a scripted model that needs no API key. ",
            "It streams the same message parts a real model would, so the chat UI behaves as usual."
        )
        .to_owned(),
        match tool_output {
            None => "> No tool was called for this reply.".to_owned(),
            Some(output) => tool_section(output),
        },
    ];

    for index in 1..=sections {
        parts.push(body_section(index));
    }

    parts.push(tips_section());
    parts.join("\n\n")
}

/// Returns the intentional failure message emitted when a question contains `"fail"`.
pub fn demo_failure() -> &'static str {
    "The demo agent failed on purpose because the message contained \"fail\"."
}

/// Builds a compact session title from free-form text (matching `agent/src/core/title.ts`).
pub fn title_from_text(text: &str, empty: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if collapsed.is_empty() {
        return empty.to_owned();
    }

    if collapsed.chars().count() <= TITLE_CHARS {
        return collapsed;
    }

    let prefix: String = collapsed.chars().take(TITLE_CHARS - 1).collect();
    format!("{prefix}…")
}

fn tool_section(tool_output: &str) -> String {
    let quote = if tool_output.chars().count() > QUOTE_CHARS {
        let head: String = tool_output.chars().take(QUOTE_CHARS).collect();
        format!("{head}…")
    } else {
        tool_output.to_owned()
    };

    format!("### What the search returned\n```json\n{quote}\n```")
}

fn body_section(index: usize) -> String {
    [
        format!("### Section {index}"),
        "1. A numbered step with `inline code`.".to_owned(),
        "2. Another step that links to [the docs](/docs).".to_owned(),
        String::new(),
        "| Part | Rendered as |".to_owned(),
        "| --- | --- |".to_owned(),
        "| Reasoning | Thinking panel |".to_owned(),
        "| Tool call | Tool card |".to_owned(),
        "| Text | Markdown |".to_owned(),
        String::new(),
        "```ts".to_owned(),
        "export function greet(name: string): string {".to_owned(),
        "  return `Hello, ${name}`;".to_owned(),
        "}".to_owned(),
        "```".to_owned(),
    ]
    .join("\n")
}

fn tips_section() -> String {
    [
        "### Try these",
        "- Include **long** for a reply that scrolls.",
        "- Include **plain** to skip the tool call.",
        "- Include **think** to watch the thinking state for about 10 seconds.",
        "- Include **fail** to see the error state.",
    ]
    .join("\n")
}
