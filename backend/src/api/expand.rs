//! Expand the strongest matches without changing the order of evidence.
use super::string;
use crate::index::Index;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

static TERM: LazyLock<Regex> = LazyLock::new(|| Regex::new("[a-z][a-z0-9_]{2,}").unwrap());
const STOP: &[&str] = &[
    "the", "and", "for", "how", "what", "where", "with", "from", "does", "into",
];

fn select(query: &str, hits: &[Value]) -> Vec<usize> {
    let query = query.to_lowercase();
    let mut terms = Vec::new();
    for word in TERM.find_iter(&query).map(|m| m.as_str()) {
        if !STOP.contains(&word) && !terms.contains(&word) {
            terms.push(word);
        }
    }

    let mut scored = Vec::new();
    for (i, hit) in hits.iter().enumerate() {
        if string(hit, "repo").is_empty() || hit["id"].as_u64().unwrap_or_default() == 0 {
            continue;
        }
        let path = string(hit, "path").to_lowercase();
        let text = format!("{} {}", string(hit, "symbol"), string(hit, "snippet")).to_lowercase();
        let mut overlap = 0.0;
        for &term in &terms {
            if path.contains(term) {
                overlap += 0.012;
            }
            if text.contains(term) {
                overlap += 0.025;
            }
        }
        scored.push((i, hit["score"].as_f64().unwrap_or(1.0) + overlap));
    }

    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored.into_iter().take(3).map(|(i, _)| i).collect()
}

pub(super) fn expansions(index: &Index, query: &str, results: &Value) -> Value {
    let mut out = json!({});
    let hits = results.as_array().map_or(&[][..], Vec::as_slice);
    let mut remaining = 6000;

    for i in select(query, hits) {
        let Ok(detail) = index.query("get_chunk", &hits[i]) else {
            continue;
        };
        let body = string(&detail, "body");
        if body.is_empty() {
            continue;
        }

        let mut units = 0;
        let mut end = 0;
        for c in body.chars() {
            if units + c.len_utf16() > remaining.min(2500) {
                break;
            }
            units += c.len_utf16();
            end += c.len_utf8();
        }
        remaining -= units;
        out[i.to_string()] = json!({
            "body": &body[..end],
            "truncated": end < body.len() || detail["truncated"] == true
        });
    }
    out
}

#[test]
fn overlap_breaks_ties_without_reordering_equal_hits() {
    let hits = (1..=4)
        .map(|id| json!({"repo":"a","id":id,"symbol":if id==4 {"Auth"} else {"the"}}))
        .collect::<Vec<_>>();
    assert_eq!(select("the AUTH auth", &hits), vec![3, 0, 1]);
}
