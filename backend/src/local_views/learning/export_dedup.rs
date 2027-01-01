use serde_json::Value;
use std::collections::HashSet;

pub(super) fn approved_negatives(
    training: &[Value],
    interaction_id: &str,
    revision: Option<&str>,
) -> HashSet<String> {
    let mut out = HashSet::new();

    for row in training {
        if row.get("source_interaction_id").and_then(Value::as_str) != Some(interaction_id)
            || row.get("source_revision").and_then(Value::as_str) != revision
        {
            continue;
        }

        let kind = row.get("kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "hard_negatives" | "hard_negative_candidates") {
            continue;
        }

        if let Some(reviewed) = row
            .pointer("/review/oracle/verified_negatives")
            .and_then(Value::as_array)
        {
            for path in reviewed.iter().filter_map(Value::as_str) {
                out.insert(path.to_owned());
            }
        } else if kind == "hard_negatives" {
            if let Some(hits) = row
                .pointer("/payload/hard_negatives")
                .and_then(Value::as_array)
            {
                for path in hits
                    .iter()
                    .filter_map(|h| h.get("path").and_then(Value::as_str))
                {
                    out.insert(path.to_owned());
                }
            }
        }
    }

    out
}

pub(super) fn starts_with_correction(query: &str) -> bool {
    let lower = query.to_ascii_lowercase();
    [
        "no",
        "actually",
        "i meant",
        "that's not",
        "that is not",
        "but",
    ]
    .iter()
    .any(|prefix| {
        lower.strip_prefix(prefix).is_some_and(|rest| {
            rest.is_empty() || !rest.chars().next().is_some_and(char::is_alphanumeric)
        })
    })
}

pub(super) fn same_task_family(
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

    let shared_files = files_a.iter().any(|file| files_b.contains(file));
    shared_files && left.intersection(&right).count() >= 2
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
