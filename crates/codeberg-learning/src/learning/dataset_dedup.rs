//! Task-family deduplication and evidence file extraction matching `local_views::learning::export_dedup`.

use std::collections::HashSet;

use serde_json::Value;

use super::dataset_types::DatasetExample;

/// Returns unique file paths referenced by an example's reviewed oracle or proposed evidence.
pub fn example_files(example: &DatasetExample) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    if let Some(files) = example
        .review
        .as_ref()
        .and_then(|r| r.oracle.as_ref())
        .and_then(|o| o.get("files"))
        .and_then(Value::as_array)
    {
        for path in files.iter().filter_map(Value::as_str) {
            if seen.insert(path.to_owned()) {
                out.push(path.to_owned());
            }
        }
    }

    if let Some(hits) = example
        .payload
        .get("proposed_evidence")
        .and_then(Value::as_array)
    {
        for path in hits
            .iter()
            .filter_map(|h| h.get("path").and_then(Value::as_str))
        {
            if seen.insert(path.to_owned()) {
                out.push(path.to_owned());
            }
        }
    }

    out
}

/// Checks semantic task-family overlap matching `local_views::learning::export_dedup`.
pub fn same_task_family(
    query_a: &str,
    files_a: &[String],
    query_b: &str,
    files_b: &[String],
) -> bool {
    let left = query_tokens(query_a);
    let right = query_tokens(query_b);

    let similar = if left.is_empty() || right.is_empty() {
        query_a.trim().eq_ignore_ascii_case(query_b.trim())
    } else {
        let shared = left.intersection(&right).count();
        (shared == left.len() && shared == right.len())
            || (shared >= 2 && (shared as f64) / (left.len().max(right.len()) as f64) >= 0.75)
    };

    if similar {
        return true;
    }

    files_a.iter().any(|f| files_b.contains(f)) && left.intersection(&right).count() >= 2
}

fn query_tokens(query: &str) -> HashSet<String> {
    const STOP: &[&str] = &[
        "a",
        "an",
        "the",
        "this",
        "that",
        "it",
        "its",
        "is",
        "are",
        "was",
        "which",
        "where",
        "who",
        "what",
        "why",
        "how",
        "do",
        "does",
        "did",
        "can",
        "please",
        "me",
        "show",
        "find",
        "identify",
        "locate",
        "tell",
        "explain",
        "ultimately",
        "value",
        "field",
        "code",
        "logic",
        "service",
        "repository",
        "repo",
        "file",
        "function",
        "implemented",
        "implementation",
        "defined",
        "of",
        "from",
        "to",
        "in",
        "by",
    ];

    let mut spaced = String::with_capacity(query.len() + 8);
    let mut prev_lower_or_digit = false;

    for ch in query.chars() {
        if prev_lower_or_digit && ch.is_ascii_uppercase() {
            spaced.push(' ');
        }

        spaced.push(ch.to_ascii_lowercase());
        prev_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
    }

    spaced
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() > 1 && !STOP.contains(word))
        .map(str::to_owned)
        .collect()
}
