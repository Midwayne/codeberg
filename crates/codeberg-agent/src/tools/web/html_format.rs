//! Markdown block/inline conversion helpers for HTML extraction.

use super::html_entities::{decode_entities, extract_href};
use regex::Regex;
use std::sync::OnceLock;

const SENTINEL_PREFIX: &str = "\u{0}CB_CODE_";
const LINK_SENTINEL_PREFIX: &str = "\u{0}CB_LINK_";
const SENTINEL_SUFFIX: &str = "\u{0}";

/// Extract `<pre>` blocks into fenced Markdown blocks replaced with safe sentinels.
pub(crate) fn extract_pre_blocks(html: &str) -> (String, Vec<String>) {
    static PRE_RE: OnceLock<Regex> = OnceLock::new();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();

    let pre_re =
        PRE_RE.get_or_init(|| Regex::new(r"(?is)<pre[^>]*>(.*?)</pre>").expect("pre regex"));
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").expect("tag regex"));

    let mut blocks = Vec::new();
    let replaced = pre_re.replace_all(html, |caps: &regex::Captures<'_>| {
        let stripped = tag_re.replace_all(&caps[1], "");
        let decoded = decode_entities(&stripped).replace("\r\n", "\n");
        let trimmed = decoded.trim_matches('\n');
        let idx = blocks.len();

        blocks.push(format!("```\n{trimmed}\n```"));
        format!("\n\n{SENTINEL_PREFIX}{idx}{SENTINEL_SUFFIX}\n\n")
    });

    (replaced.into_owned(), blocks)
}

/// Convert inline code, links, headings, list items, and block boundaries to Markdown/newlines.
/// Returns the formatted text and decoded link URLs protected by sentinels against double-decoding.
pub(crate) fn format_inline_and_blocks(html: &str) -> (String, Vec<String>) {
    static INLINE_CODE_RE: OnceLock<Regex> = OnceLock::new();
    static LINK_RE: OnceLock<Regex> = OnceLock::new();
    static HEADING_RES: OnceLock<Vec<(usize, Regex)>> = OnceLock::new();
    static LI_OPEN_RE: OnceLock<Regex> = OnceLock::new();
    static BR_RE: OnceLock<Regex> = OnceLock::new();
    static BLOCK_CLOSE_RE: OnceLock<Regex> = OnceLock::new();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();

    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").expect("tag regex"));

    let code_re = INLINE_CODE_RE
        .get_or_init(|| Regex::new(r"(?is)<code[^>]*>(.*?)</code>").expect("code regex"));
    let mut out = code_re
        .replace_all(html, |caps: &regex::Captures<'_>| {
            let inner = tag_re.replace_all(&caps[1], "");
            let trimmed = inner.trim();

            if trimmed.is_empty() {
                String::new()
            } else {
                format!("`{trimmed}`")
            }
        })
        .into_owned();

    let mut links = Vec::new();
    let link_re =
        LINK_RE.get_or_init(|| Regex::new(r"(?is)<a\b([^>]*)>(.*?)</a>").expect("link regex"));
    out = link_re
        .replace_all(&out, |caps: &regex::Captures<'_>| {
            let label = collapse_single_line(&tag_re.replace_all(&caps[2], ""));

            match extract_href(&caps[1]) {
                Some(href) => {
                    let idx = links.len();
                    links.push(href);
                    let token = format!("{LINK_SENTINEL_PREFIX}{idx}{SENTINEL_SUFFIX}");

                    if label.is_empty() {
                        token
                    } else {
                        format!("[{label}]({token})")
                    }
                }
                None => label,
            }
        })
        .into_owned();

    let heading_res = HEADING_RES.get_or_init(|| {
        (1..=6)
            .map(|level| {
                let pat = format!(r"(?is)<h{level}[^>]*>(.*?)</h{level}>");
                (level, Regex::new(&pat).expect("heading regex"))
            })
            .collect()
    });

    for (level, re) in heading_res {
        let hashes = "#".repeat(*level);
        out = re
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let heading = collapse_single_line(&tag_re.replace_all(&caps[1], ""));
                format!("\n\n{hashes} {heading}\n\n")
            })
            .into_owned();
    }

    let li_open = LI_OPEN_RE.get_or_init(|| Regex::new(r"(?i)<li[^>]*>").expect("li regex"));
    let br_re = BR_RE.get_or_init(|| Regex::new(r"(?i)<br\s*/?>").expect("br regex"));
    let block_close = BLOCK_CLOSE_RE.get_or_init(|| {
        Regex::new(
            r"(?i)</(p|div|section|article|header|footer|li|ul|ol|tr|table|h[1-6]|blockquote|figure|main|nav|aside)>",
        )
        .expect("block close regex")
    });

    out = li_open.replace_all(&out, "\n- ").into_owned();
    out = br_re.replace_all(&out, "\n").into_owned();
    out = block_close.replace_all(&out, "\n").into_owned();

    (tag_re.replace_all(&out, " ").into_owned(), links)
}

/// Restore extracted fenced code blocks and link targets in place of their sentinels.
pub(crate) fn restore_placeholders(input: &str, blocks: &[String], links: &[String]) -> String {
    let mut out = input.to_owned();

    for (idx, link) in links.iter().enumerate() {
        let token = format!("{LINK_SENTINEL_PREFIX}{idx}{SENTINEL_SUFFIX}");
        out = out.replace(&token, link);
    }

    for (idx, block) in blocks.iter().enumerate() {
        let token = format!("{SENTINEL_PREFIX}{idx}{SENTINEL_SUFFIX}");
        out = out.replace(&token, block);
    }

    out
}

/// Collapse all ASCII/Unicode whitespace runs into single spaces.
pub(crate) fn collapse_single_line(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}
