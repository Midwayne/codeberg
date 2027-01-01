//! Native `context_read` implementation supporting directory listings and paged reads.

use std::fs;

use serde::{Deserialize, Serialize};

use super::limits::{clamp_int, safe_cut_utf8, safe_start_utf8, MAX_CONTEXT_CHARS, MAX_READ_LINES};
use super::store::ContextStore;
use super::text_stream::{read_segments, TextSegment};

const MAX_DIR_ENTRIES: usize = 500;
const DEFAULT_PAGE_LINES: usize = 200;

/// Parameters accepted by `context_read`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReadInput {
    pub path: String,
    pub start_line: Option<i64>,
    pub end_line: Option<i64>,
    pub start_column: Option<i64>,
}

/// Read a dynamic-context file page or list a directory inside the store's allowed roots.
pub fn read_context(
    store: &ContextStore,
    path: &str,
    start_line: Option<i64>,
    end_line: Option<i64>,
    start_column: Option<i64>,
) -> String {
    let Some(real) = store.resolve(path) else {
        return "error: path not found or not allowed".to_owned();
    };

    let Ok(meta) = fs::metadata(&real) else {
        return "error: file is unreadable or too large".to_owned();
    };

    if meta.is_dir() {
        return list_directory(&real);
    }

    if !meta.is_file() {
        return "error: path is not a file".to_owned();
    }

    let Ok(segments) = read_segments(&real) else {
        return "error: file is unreadable or too large".to_owned();
    };

    format_page(&segments, start_line, end_line, start_column)
}

fn list_directory(dir: &std::path::Path) -> String {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return "error: file is unreadable or too large".to_owned();
    };

    let mut entries: Vec<String> = read_dir
        .filter_map(Result::ok)
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);

            if is_dir {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect();

    entries.sort();
    entries.truncate(MAX_DIR_ENTRIES);

    entries.join("\n")
}

fn format_page(
    segments: &[TextSegment],
    start_line: Option<i64>,
    end_line: Option<i64>,
    start_column: Option<i64>,
) -> String {
    let start = clamp_int(start_line, 1, usize::MAX / 2);
    let column = clamp_int(start_column, 1, usize::MAX / 2);
    let default_end = start.saturating_add(DEFAULT_PAGE_LINES - 1);
    let requested_end = clamp_int(end_line, default_end, usize::MAX / 2);
    let end = start.saturating_add(MAX_READ_LINES - 1).min(requested_end);

    let mut parts: Vec<String> = Vec::new();
    let mut used = 0usize;

    for segment in segments {
        if segment.line < start {
            continue;
        }

        let char_len = segment.text.chars().count();
        let offset_chars = if segment.line == start {
            column.saturating_sub(segment.column)
        } else {
            0
        };

        if offset_chars > char_len || (offset_chars == char_len && !segment.end) {
            continue;
        }

        let byte_offset = safe_start_utf8(&segment.text, offset_chars);
        let next_col = segment.column + offset_chars;
        let next_text = &segment.text[byte_offset..];
        let label = format_label(segment.line, next_col);
        let used_with_label = used + label.chars().count() + 1;

        if segment.line > start.max(end) || used_with_label >= MAX_CONTEXT_CHARS {
            return continuation(&parts, segment.line, next_col);
        }

        let room = MAX_CONTEXT_CHARS - used_with_label;
        let cut = safe_cut_utf8(next_text, room);
        let shown = &next_text[..cut];
        let piece = format!("{label}{shown}");
        used += piece.chars().count() + 1;
        parts.push(piece);

        if cut < next_text.len() {
            let resume_col = next_col + shown.chars().count();

            return continuation(&parts, segment.line, resume_col);
        }
    }

    if parts.is_empty() {
        "error: requested position is past end of file".to_owned()
    } else {
        parts.join("\n")
    }
}

fn format_label(line: usize, column: usize) -> String {
    if column > 1 {
        format!("{line}:{column}|")
    } else {
        format!("{line}|")
    }
}

fn continuation(parts: &[String], next_line: usize, next_col: usize) -> String {
    format!(
        "{}\n[More text: use context_read with next_start_line={next_line}; next_start_column={next_col} as start_line/start_column.]",
        parts.join("\n")
    )
}
