//! Saved-message comparison for the default, locale-independent case mapping.
//! Browser search uses JavaScript string positions, measured in UTF-16 units.
#[cfg(unix)]
mod records;
#[cfg(unix)]
pub use records::{json_search, sqlite_search, Scope};

use serde_json::{json, Value};
use std::string::FromUtf16Error;

pub struct Query {
    needle: String,
    units: usize,
}

impl Query {
    pub fn new(query: &str) -> Option<Self> {
        let needle = query.trim_matches(js_space).to_lowercase();
        if needle.is_empty() {
            return None;
        }

        let units = needle.encode_utf16().count();
        Some(Self { needle, units })
    }

    pub fn message(&self, message: &Value, index: usize) -> Result<Option<Value>, FromUtf16Error> {
        message_hit(Some(self), message, index)
    }

    fn snippet(&self, text: &str) -> Result<Option<String>, FromUtf16Error> {
        let folded = text.to_lowercase();
        let Some(byte) = folded.find(&self.needle) else {
            return Ok(None);
        };

        // JS locates the match in folded text but slices the original.
        let at = folded[..byte].encode_utf16().count();
        let start = at.saturating_sub(55);
        let end = at + self.units + 95;
        let mut units = text.encode_utf16().skip(start);
        let window: Vec<_> = units.by_ref().take(end - start).collect();

        // A JS slice can end on a lone surrogate. Decline that comparison
        // rather than silently returning a replacement character.
        let mut result = normalize(&String::from_utf16(&window)?);
        if start > 0 {
            result.insert(0, '…');
        }
        if units.next().is_some() {
            result.push('…');
        }

        Ok(Some(result))
    }
}

fn message_id(message: &Value, index: usize, fallback: bool) -> Option<String> {
    let role @ ("assistant" | "user") = message["role"].as_str()? else {
        return None;
    };

    message["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .or_else(|| fallback.then(|| format!("{role}-{index}")))
}

fn message_hit(
    query: Option<&Query>,
    message: &Value,
    index: usize,
) -> Result<Option<Value>, FromUtf16Error> {
    let Some(id) = message_id(message, index, query.is_some()) else {
        return Ok(None);
    };

    let text = conversational_text(message);
    let snippet = match query {
        Some(query) => match query.snippet(&text)? {
            Some(snippet) => snippet,
            None => return Ok(None),
        },
        None => preview(&text)?,
    };

    Ok(Some(
        json!({"messageId":id,"role":message["role"],"snippet":snippet}),
    ))
}

fn preview(text: &str) -> Result<String, FromUtf16Error> {
    let text = normalize(text);
    let mut units = text.encode_utf16();
    let start: Vec<_> = units.by_ref().take(150).collect();
    if units.next().is_none() {
        return Ok(text);
    }

    Ok(format!("{}…", String::from_utf16(&start)?))
}

fn conversational_text(message: &Value) -> String {
    let Some(parts) = message["parts"].as_array() else {
        return String::new();
    };

    parts
        .iter()
        .filter(|part| part["type"] == "text")
        .map(|part| part["text"].as_str().unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalize(text: &str) -> String {
    text.split(js_space)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn js_space(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}
