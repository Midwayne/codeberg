//! Lexical fallback search used when embedding tools (`hybrid_search`/`search`) are absent.

use std::collections::HashSet;
use std::sync::Arc;

use regex::Regex;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::hits::{extract_grep_hits, extract_hits, unwrap_result_value, SearchHit};
use crate::tools::codebase_trait::{CodeSearchBackend, CodeSearchError};

const STOP_WORDS: &[&str] = &[
    "the", "a", "an", "is", "are", "was", "where", "how", "what", "which", "does", "do", "in",
    "of", "to", "for", "and", "or", "with", "from", "by", "on", "at",
];

/// Filters passed to lexical fallback searches.
#[derive(Debug, Clone, Default)]
pub struct LexicalQuery<'a> {
    pub query: &'a str,
    pub repo: Option<&'a str>,
    pub path_glob: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub k: usize,
    pub has_find_symbol: bool,
}

/// Picks the strongest search term from natural-language input, matching `lexical.rs`.
pub fn lexical_term(query: &str) -> Option<String> {
    let mut best = "";
    let mut code = "";

    for raw in query.split_whitespace() {
        let word = raw.trim_matches(|c: char| ".,;:!?\"'()[]{}".contains(c));

        if word.len() < 3 || STOP_WORDS.iter().any(|s| s.eq_ignore_ascii_case(word)) {
            continue;
        }

        if word.len() > best.len() {
            best = word;
        }

        let looks_like_code = word.contains(['_', '-'])
            || word.chars().any(|c| c.is_ascii_digit())
            || word.chars().skip(1).any(|c| c.is_ascii_uppercase());

        if looks_like_code && word.len() > code.len() {
            code = word;
        }
    }

    if !code.is_empty() {
        return Some(code.to_owned());
    }

    (!best.is_empty()).then(|| best.to_owned())
}

/// Builds a case-insensitive regex matching `term` on identifier boundaries.
pub fn lexical_pattern(term: &str) -> String {
    let boundary = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            r"\b"
        } else {
            ""
        }
    };
    let start = term.chars().next().map_or("", boundary);
    let end = term.chars().next_back().map_or("", boundary);

    format!("(?i){start}{}{end}", regex::escape(term))
}

/// Extracts unique lowercase query terms used for expansion overlap scoring.
pub fn query_terms(query: &str) -> Vec<String> {
    let re = Regex::new("[a-z][a-z0-9_]{2,}").expect("static regex");
    let lowered = query.to_lowercase();
    let stop = [
        "the", "and", "for", "how", "what", "where", "with", "from", "does", "into",
    ];
    let mut terms = Vec::new();

    for matched in re.find_iter(&lowered) {
        let word = matched.as_str();

        if !stop.contains(&word) && !terms.iter().any(|existing| existing == word) {
            terms.push(word.to_owned());
        }
    }

    terms
}

/// Runs lexical fallback via `find_symbol` (when advertised) and `grep`.
pub async fn run_lexical_fallback(
    backend: &Arc<dyn CodeSearchBackend>,
    req: LexicalQuery<'_>,
    cancel: CancellationToken,
) -> Result<Vec<SearchHit>, CodeSearchError> {
    let Some(term) = lexical_term(req.query) else {
        return Ok(Vec::new());
    };

    let mut hits = Vec::new();
    let mut seen = HashSet::new();

    if req.has_find_symbol && req.path_glob.is_none() {
        let mut args = json!({ "name": term, "limit": req.k });
        insert_opt(&mut args, "repo", req.repo);
        insert_opt(&mut args, "kind", req.kind);

        if let Ok(result) = backend.call_tool("find_symbol", args, cancel.clone()).await {
            for hit in extract_hits(&unwrap_result_value(result), req.repo) {
                if seen.insert(hit.chunk_key()) {
                    hits.push(hit);
                }
            }
        }
    }

    if req.kind.is_none() || hits.is_empty() {
        let mut args = json!({
            "pattern": lexical_pattern(&term),
            "literal": false,
            "limit": (req.k * 2).min(64),
        });
        insert_opt(&mut args, "repo", req.repo);
        insert_opt(&mut args, "path_glob", req.path_glob);

        match backend.call_tool("grep", args, cancel).await {
            Ok(result) => {
                for hit in extract_grep_hits(&unwrap_result_value(result), req.repo) {
                    if seen.insert(hit.chunk_key()) {
                        hits.push(hit);
                    }
                }
            }
            Err(err) if hits.is_empty() => return Err(err),
            Err(_) => {}
        }
    }

    hits.truncate(req.k);

    Ok(hits)
}

fn insert_opt(target: &mut Value, key: &str, value: Option<&str>) {
    if let Some(val) = value.filter(|s| !s.is_empty()) {
        target[key] = json!(val);
    }
}
