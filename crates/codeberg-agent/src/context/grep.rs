//! Native `context_grep` implementation with literal and linear-time regex matching.

use std::path::PathBuf;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::grep_walk::{collect_files, exceeds_regex_group_depth};
use super::limits::{
    clamp_int, safe_cut_utf8, safe_start_utf8, MAX_CONTEXT_CHARS, MAX_GREP_PATTERN,
    MAX_REGEX_GROUP_DEPTH, MAX_SEGMENT_CHARS,
};
use super::store::ContextStore;
use super::text_stream::read_segments;

const EXCERPT_PREFIX: usize = 160;
const OUTPUT_LIMIT: &str = "[Output limit reached; narrow the path or pattern.]";
const MATCH_LIMIT: &str = "[Match limit reached; narrow the path or pattern.]";

/// Parameters accepted by `context_grep`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GrepInput {
    pub pattern: String,
    pub path: Option<String>,
    pub literal: Option<bool>,
    pub limit: Option<i64>,
}

/// Search dynamic-context files line by line and return bounded `path:line:excerpt` hits.
pub fn grep_context(store: &ContextStore, input: &GrepInput) -> String {
    if input.pattern.is_empty() {
        return "error: pattern is required".to_owned();
    }

    if input.pattern.chars().count() > MAX_GREP_PATTERN {
        return format!(
            "error: pattern is too long (maximum {MAX_GREP_PATTERN} characters); use a shorter distinctive fragment"
        );
    }

    let is_literal = input.literal.unwrap_or(true);

    if is_literal && input.pattern.contains('\n') {
        return "error: context_grep matches one line at a time; search for a distinctive line, then use context_read".to_owned();
    }

    let regex = if is_literal {
        None
    } else {
        if exceeds_regex_group_depth(&input.pattern) {
            return format!(
                "error: regular expressions support at most {MAX_REGEX_GROUP_DEPTH} nested groups; simplify the pattern or use literal search"
            );
        }

        match Regex::new(&input.pattern) {
            Ok(compiled) => Some(compiled),
            Err(err) => return format!("error: invalid regular expression: {err}"),
        }
    };

    let target = input.path.as_deref().unwrap_or(".");
    let files = collect_files(store, target);

    if files.is_empty() {
        return "error: path not found or not allowed".to_owned();
    }

    let limit = clamp_int(input.limit, 40, 100);
    let output_room = MAX_CONTEXT_CHARS
        .saturating_sub(OUTPUT_LIMIT.len().max(MATCH_LIMIT.len()))
        .saturating_sub(1);

    search_files(&files, &input.pattern, regex.as_ref(), limit, output_room)
}

fn search_files(
    files: &[PathBuf],
    literal: &str,
    regex: Option<&Regex>,
    limit: usize,
    output_room: usize,
) -> String {
    let mut rows = Vec::new();
    let mut size = 0usize;
    let mut count = 0usize;

    for file in files {
        let segments = match read_segments(file) {
            Ok(segs) => segs,
            Err(_) => {
                let note = format!("skipped (unreadable or too large): {}", file.display());

                if size + note.chars().count() > output_room {
                    rows.push(OUTPUT_LIMIT.to_owned());
                    return rows.join("\n");
                }

                size += note.chars().count() + 1;
                rows.push(note);
                continue;
            }
        };

        let mut line_text = String::new();
        let mut line_num = 1usize;

        for seg in segments {
            if line_text.is_empty() {
                line_num = seg.line;
            }

            line_text.push_str(&seg.text);

            if !seg.end {
                continue;
            }

            let found = match regex {
                Some(re) => re.find(&line_text).map(|m| (m.start(), m.end())),
                None => line_text
                    .find(literal)
                    .map(|start| (start, start + literal.len())),
            };

            if let Some((start_b, end_b)) = found {
                let row = format!(
                    "{}:{}",
                    file.display(),
                    format_excerpt(line_num, &line_text, start_b, end_b)
                );

                if size + row.chars().count() > output_room {
                    rows.push(OUTPUT_LIMIT.to_owned());
                    return rows.join("\n");
                }

                size += row.chars().count() + 1;
                rows.push(row);
                count += 1;

                if count >= limit {
                    rows.push(MATCH_LIMIT.to_owned());
                    return rows.join("\n");
                }
            }

            line_text.clear();
        }
    }

    if rows.is_empty() {
        "no matches".to_owned()
    } else {
        rows.join("\n")
    }
}

fn format_excerpt(line: usize, text: &str, match_start_b: usize, match_end_b: usize) -> String {
    let match_char = text[..match_start_b].chars().count();
    let match_len = text[match_start_b..match_end_b].chars().count();
    let prefix = EXCERPT_PREFIX.min(MAX_SEGMENT_CHARS.saturating_sub(match_len));
    let start_char = match_char.saturating_sub(prefix);
    let start_b = safe_start_utf8(text, start_char);
    let rest = &text[start_b..];
    let shown_end = safe_cut_utf8(rest, MAX_SEGMENT_CHARS);
    let shown = &rest[..shown_end];

    if start_char == 0 && shown.len() == text.len() {
        return format!("{line}:{shown}");
    }

    let col = start_char + 1;
    let match_col = match_char + 1;

    format!(
        "{line}:{shown} [excerpt; column={col}; match_column={match_col}; match_length={match_len}; use context_read start_line={line} start_column={match_col}]"
    )
}
