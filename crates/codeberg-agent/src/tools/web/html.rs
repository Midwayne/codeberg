//! Bounded HTML-to-Markdown/text extractor stripping chrome and preserving structure.

use super::html_entities::{cap_text, decode_entities};
use super::html_format::{
    collapse_single_line, extract_pre_blocks, format_inline_and_blocks, restore_placeholders,
};
use regex::Regex;
use std::sync::OnceLock;

/// Title and body extracted from an HTML document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedPage {
    pub title: String,
    pub text: String,
}

/// Extract readable Markdown-like text from HTML, enforcing `max_chars`.
/// Returns `(page, truncated)`.
pub fn html_to_markdown(html: &str, max_chars: usize) -> (ExtractedPage, bool) {
    let page = html_to_text(html);
    let (text, truncated) = cap_text(&page.text, max_chars);

    (
        ExtractedPage {
            title: page.title,
            text,
        },
        truncated,
    )
}

/// Convert HTML to readable Markdown-like text without applying a character cap.
pub fn html_to_text(html: &str) -> ExtractedPage {
    let sanitized = html.replace('\0', "");
    let title = extract_title(&sanitized);

    let mut body = strip_non_content(&sanitized);
    body = isolate_main_content(&body);

    let (with_placeholders, code_blocks) = extract_pre_blocks(&body);
    let (formatted, links) = format_inline_and_blocks(&with_placeholders);
    let normalized = normalize_whitespace(&decode_entities(&formatted));
    let text = restore_placeholders(&normalized, &code_blocks, &links)
        .trim()
        .to_owned();

    ExtractedPage { title, text }
}

fn extract_title(html: &str) -> String {
    static TITLE_RE: OnceLock<Regex> = OnceLock::new();
    let re = TITLE_RE
        .get_or_init(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("valid title regex"));

    let raw = re
        .captures(html)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str())
        .unwrap_or("");

    collapse_single_line(&decode_entities(raw))
}

fn strip_non_content(html: &str) -> String {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    let regexes = PATTERNS.get_or_init(|| {
        [
            r"(?s)<!--.*?-->",
            r"(?is)<script[^>]*>.*?</script>",
            r"(?is)<style[^>]*>.*?</style>",
            r"(?is)<noscript[^>]*>.*?</noscript>",
            r"(?is)<template[^>]*>.*?</template>",
            r"(?is)<svg[^>]*>.*?</svg>",
            r"(?is)<head[^>]*>.*?</head>",
        ]
        .into_iter()
        .map(|pat| Regex::new(pat).expect("valid strip regex"))
        .collect()
    });

    let mut out = html.to_owned();

    for re in regexes {
        out = re.replace_all(&out, " ").into_owned();
    }

    out
}

fn isolate_main_content(html: &str) -> String {
    static MAIN_RE: OnceLock<Regex> = OnceLock::new();
    static ARTICLE_RE: OnceLock<Regex> = OnceLock::new();
    static CHROME_RE: OnceLock<Vec<Regex>> = OnceLock::new();

    let main_re =
        MAIN_RE.get_or_init(|| Regex::new(r"(?is)<main[^>]*>(.*?)</main>").expect("main regex"));

    if let Some(caps) = main_re.captures(html) {
        let content = caps.get(1).map(|m| m.as_str()).unwrap_or("");

        if !content.trim().is_empty() {
            return content.to_owned();
        }
    }

    let article_re = ARTICLE_RE
        .get_or_init(|| Regex::new(r"(?is)<article[^>]*>(.*?)</article>").expect("article regex"));

    if let Some(largest) = article_re
        .captures_iter(html)
        .filter_map(|caps| caps.get(1).map(|m| m.as_str()))
        .filter(|content| !content.trim().is_empty())
        .max_by_key(|content| content.len())
    {
        return largest.to_owned();
    }

    let chrome = CHROME_RE.get_or_init(|| {
        [
            r"(?is)<nav[^>]*>.*?</nav>",
            r"(?is)<header[^>]*>.*?</header>",
            r"(?is)<footer[^>]*>.*?</footer>",
            r"(?is)<aside[^>]*>.*?</aside>",
        ]
        .into_iter()
        .map(|pat| Regex::new(pat).expect("chrome regex"))
        .collect()
    });

    let mut out = html.to_owned();

    for re in chrome {
        out = re.replace_all(&out, " ").into_owned();
    }

    out
}

fn normalize_whitespace(input: &str) -> String {
    static HORIZ_WS: OnceLock<Regex> = OnceLock::new();
    static LINE_PAD: OnceLock<Regex> = OnceLock::new();
    static MULTI_NL: OnceLock<Regex> = OnceLock::new();

    let horiz = HORIZ_WS.get_or_init(|| Regex::new(r"[ \t\x0c\x0b\r]+").expect("ws regex"));
    let line_pad = LINE_PAD.get_or_init(|| Regex::new(r" *\n *").expect("line pad regex"));
    let multi_nl = MULTI_NL.get_or_init(|| Regex::new(r"\n{3,}").expect("multi nl regex"));

    let collapsed = horiz.replace_all(input, " ");
    let trimmed_lines = line_pad.replace_all(&collapsed, "\n");

    multi_nl.replace_all(&trimmed_lines, "\n\n").into_owned()
}
