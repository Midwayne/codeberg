//! Filtering and grep-style querying over working-list entries.

use regex::RegexBuilder;

use super::types::{
    ReadInput, ReadResult, WorklistData, WorklistEntry, WorklistError, MAX_WORKLIST_ENTRIES,
};
use crate::context::exceeds_regex_group_depth;

/// Default maximum entries returned by `worklist_read`.
pub const DEFAULT_READ_LIMIT: usize = 100;

/// Maximum pattern length accepted by `worklist_read`.
pub const MAX_PATTERN_CHARS: usize = 500;

/// Filter working-list entries chronologically, keeping the most recent `limit` matches.
pub fn query_worklist(data: &WorklistData, input: &ReadInput) -> Result<ReadResult, WorklistError> {
    let include_retired = input.include_retired.unwrap_or(false);
    let tag_filter = input
        .tag
        .as_deref()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty());
    let limit = clamp_read_limit(input.limit);
    let matcher = build_matcher(input)?;

    let matched: Vec<WorklistEntry> = data
        .entries
        .iter()
        .filter(|entry| include_retired || entry.retired.is_none())
        .filter(|entry| match &tag_filter {
            Some(tag) => entry
                .tags
                .as_ref()
                .is_some_and(|tags| tags.iter().any(|t| t == tag)),
            None => true,
        })
        .filter(|entry| matcher(&searchable_text(entry)))
        .cloned()
        .collect();

    let retired_count = data.entries.iter().filter(|e| e.retired.is_some()).count();
    let total_matched = matched.len();
    let skip = total_matched.saturating_sub(limit);
    let entries = matched[skip..].to_vec();

    let note = if entries.len() < total_matched {
        Some(format!(
            "Showing the {} most recent of {total_matched} matches; narrow with pattern or tag, or raise limit.",
            entries.len()
        ))
    } else {
        None
    };

    Ok(ReadResult {
        entries,
        matched: total_matched,
        active: data.entries.len().saturating_sub(retired_count),
        retired: retired_count,
        note,
    })
}

type TextMatcher = Box<dyn Fn(&str) -> bool>;

fn build_matcher(input: &ReadInput) -> Result<TextMatcher, WorklistError> {
    let pattern = input.pattern.as_deref().unwrap_or("");

    if pattern.is_empty() {
        return Ok(Box::new(|_| true));
    }

    if pattern.chars().count() > MAX_PATTERN_CHARS {
        return Err(WorklistError::Validation(format!(
            "Keep pattern under {MAX_PATTERN_CHARS} characters."
        )));
    }

    if !input.regex.unwrap_or(false) {
        let needle = pattern.to_lowercase();

        return Ok(Box::new(move |text| text.to_lowercase().contains(&needle)));
    }

    if exceeds_regex_group_depth(pattern) {
        return Err(WorklistError::Validation(
            "The regular expression nests too many groups.".to_owned(),
        ));
    }

    let regex = RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .map_err(|err| WorklistError::Validation(format!("Invalid regular expression: {err}")))?;

    Ok(Box::new(move |text| regex.is_match(text)))
}

fn searchable_text(entry: &WorklistEntry) -> String {
    match &entry.tags {
        Some(tags) if !tags.is_empty() => format!("{}\n{}", entry.text, tags.join(" ")),
        _ => entry.text.clone(),
    }
}

fn clamp_read_limit(value: Option<i64>) -> usize {
    let raw = value.unwrap_or(DEFAULT_READ_LIMIT as i64);

    if raw < 1 {
        return 1;
    }

    (raw as usize).min(MAX_WORKLIST_ENTRIES)
}
