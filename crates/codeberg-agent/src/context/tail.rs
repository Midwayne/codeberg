//! Native `context_tail` implementation returning trailing lines bounded by size and count.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::limits::{
    clamp_int, safe_start_utf8, MAX_CONTEXT_CHARS, MAX_SEGMENT_CHARS, MAX_TAIL_LINES,
};
use super::store::ContextStore;
use super::text_stream::read_segments;

const DEFAULT_TAIL_LINES: usize = 80;

/// Parameters accepted by `context_tail`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TailInput {
    pub path: String,
    pub lines: Option<i64>,
}

/// Return the last lines of a dynamic-context file within `MAX_CONTEXT_CHARS`.
pub fn tail_context(store: &ContextStore, path: &str, lines: Option<i64>) -> String {
    let Some(real) = store.resolve(path) else {
        return "error: path not found or not allowed".to_owned();
    };

    let Ok(segments) = read_segments(&real) else {
        return "error: file is unreadable or too large".to_owned();
    };

    let limit = clamp_int(lines, DEFAULT_TAIL_LINES, MAX_TAIL_LINES);
    let mut kept: VecDeque<String> = VecDeque::new();
    let mut text = String::new();
    let mut total_size = 0usize;

    for seg in segments {
        text.push_str(&seg.text);

        let chars = text.chars().count();

        if chars > MAX_SEGMENT_CHARS {
            let cut = safe_start_utf8(&text, chars - MAX_SEGMENT_CHARS);
            text = text[cut..].to_owned();
        }

        if !seg.end {
            continue;
        }

        let seg_chars = seg.text.chars().count();
        let kept_chars = text.chars().count();
        let col = (seg.column + seg_chars).saturating_sub(kept_chars).max(1);
        let label = if col > 1 {
            format!("{}:{col}|", seg.line)
        } else {
            format!("{}|", seg.line)
        };
        let entry = format!("{label}{text}");
        let entry_len = entry.chars().count() + 1;

        total_size += entry_len;
        kept.push_back(entry);
        text.clear();

        while kept.len() > limit || total_size > MAX_CONTEXT_CHARS {
            if let Some(removed) = kept.pop_front() {
                total_size = total_size.saturating_sub(removed.chars().count() + 1);
            } else {
                break;
            }
        }
    }

    kept.into_iter().collect::<Vec<_>>().join("\n")
}
