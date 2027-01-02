//! HTML entity decoding and Markdown link formatting helpers.

use regex::Regex;
use std::sync::OnceLock;

/// Decode standard named HTML entities plus decimal and hexadecimal numeric entities.
pub(crate) fn decode_entities(input: &str) -> String {
    static ENTITY_RE: OnceLock<Regex> = OnceLock::new();
    let re = ENTITY_RE.get_or_init(|| {
        Regex::new(r"(?i)&(#x?[0-9a-f]+|[a-z][a-z0-9]*);").expect("valid entity regex")
    });

    re.replace_all(input, |caps: &regex::Captures<'_>| {
        let code = &caps[1];

        if let Some(num) = code.strip_prefix('#') {
            let parsed = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X'))
            {
                u32::from_str_radix(hex, 16).ok()
            } else {
                num.parse::<u32>().ok()
            };

            return match parsed {
                Some(0) => String::new(),
                Some(cp) => char::from_u32(cp)
                    .map(|ch| ch.to_string())
                    .unwrap_or_default(),
                None => caps[0].to_owned(),
            };
        }

        match named_entity(&code.to_ascii_lowercase()) {
            Some(replacement) => replacement.to_owned(),
            None => caps[0].to_owned(),
        }
    })
    .into_owned()
}

fn named_entity(name: &str) -> Option<&'static str> {
    match name {
        "amp" => Some("&"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "quot" => Some("\""),
        "apos" => Some("'"),
        "nbsp" => Some(" "),
        "mdash" => Some("—"),
        "ndash" => Some("–"),
        "hellip" => Some("…"),
        "copy" => Some("©"),
        "reg" => Some("®"),
        "trade" => Some("™"),
        _ => None,
    }
}

/// Extract an `href` attribute value from an `<a>` opening tag's attribute string.
pub(crate) fn extract_href(attrs: &str) -> Option<String> {
    static HREF_RE: OnceLock<Regex> = OnceLock::new();
    let re = HREF_RE.get_or_init(|| {
        Regex::new(r#"(?i)\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#)
            .expect("valid href regex")
    });

    let caps = re.captures(attrs)?;
    let raw = caps
        .get(1)
        .or_else(|| caps.get(2))
        .or_else(|| caps.get(3))?
        .as_str();

    let decoded = decode_entities(raw).trim().to_owned();

    if is_safe_link_target(&decoded) {
        Some(decoded)
    } else {
        None
    }
}

fn is_safe_link_target(href: &str) -> bool {
    if href.is_empty() {
        return false;
    }

    let lower = href.to_ascii_lowercase();

    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with('/')
        || lower.starts_with('#')
        || lower.starts_with("./")
        || lower.starts_with("../")
    {
        return true;
    }

    // Allow bare relative paths only when no scheme delimiter precedes path/query/hash.
    let prefix_end = href.find(['/', '?', '#']).unwrap_or(href.len());
    !href[..prefix_end].contains(':')
}

/// Cap text to `max_chars` Unicode scalar values, appending a truncation marker when cut.
pub(crate) fn cap_text(text: &str, max_chars: usize) -> (String, bool) {
    let mut indices = text.char_indices();

    if let Some((byte_idx, _)) = indices.nth(max_chars) {
        (format!("{}\n\n[truncated]", &text[..byte_idx]), true)
    } else {
        (text.to_owned(), false)
    }
}
