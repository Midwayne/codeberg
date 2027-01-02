//! Round-robin interleaving and size bounding for `search_bundle`.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::hits::SearchHit;
use crate::context::safe_cut_utf8;

pub const MAX_BUNDLE_CHARS: usize = 10_000;
pub const MAX_BUNDLE_HITS: usize = 8;
const MAX_BUNDLE_BODY_BUDGET: usize = 6_000;
const MAX_HIT_BODY_CHARS: usize = 1_500;
const MAX_SNIPPET_CHARS: usize = 160;
const MAX_BUNDLE_ERRORS: usize = 12;
pub const MAX_ERROR_CHARS: usize = 200;

/// Partial failure recorded without aborting the remaining bundle queries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleError {
    pub repo: String,
    pub stage: &'static str,
    pub error: String,
}

/// Bounded response payload returned by `search_bundle`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EvidenceBundle {
    pub evidence: Vec<SearchHit>,
    pub errors: Vec<BundleError>,
    pub omitted: usize,
}

/// Interleaves hit groups round-robin by rank and deduplicates by `chunk_key`.
pub fn interleave_hits(groups: Vec<Vec<SearchHit>>) -> Vec<SearchHit> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for rank in 0..MAX_BUNDLE_HITS {
        for group in &groups {
            let Some(hit) = group.get(rank) else {
                continue;
            };

            if seen.insert(hit.chunk_key()) {
                out.push(hit.clone());
            }
        }
    }

    out
}

/// Serializes and bounds evidence, bodies, snippets, and partial errors within `MAX_BUNDLE_CHARS`.
pub fn bound_bundle(
    hits: Vec<SearchHit>,
    mut errors: Vec<BundleError>,
    omitted: usize,
) -> EvidenceBundle {
    errors.truncate(MAX_BUNDLE_ERRORS);

    let mut bundle = EvidenceBundle {
        evidence: Vec::new(),
        errors,
        omitted,
    };
    let mut body_budget = MAX_BUNDLE_BODY_BUDGET;

    for mut hit in hits {
        hit.snippet = truncate_chars(&hit.snippet, MAX_SNIPPET_CHARS);

        if let Some(full_body) = hit.body.take() {
            let limit = MAX_HIT_BODY_CHARS.min(body_budget);
            let cut = safe_cut_utf8(&full_body, limit);
            let trimmed = full_body[..cut].to_owned();
            hit.truncated = Some(hit.truncated.unwrap_or(false) || cut < full_body.len());
            hit.body = Some(trimmed);
        }

        bundle.evidence.push(hit);

        while json_len(&bundle) > MAX_BUNDLE_CHARS {
            let Some(last) = bundle.evidence.last_mut() else {
                break;
            };
            let Some(body) = last.body.as_mut().filter(|b| !b.is_empty()) else {
                break;
            };
            let half = safe_cut_utf8(body, body.chars().count() / 2);
            body.truncate(half);
            last.truncated = Some(true);
        }

        if json_len(&bundle) > MAX_BUNDLE_CHARS {
            bundle.evidence.pop();
            bundle.omitted += 1;
        } else if let Some(body) = bundle.evidence.last().and_then(|h| h.body.as_ref()) {
            body_budget = body_budget.saturating_sub(body.chars().count());
        }
    }

    bundle
}

/// Truncates `text` to at most `max_chars` Unicode scalar values.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    text[..safe_cut_utf8(text, max_chars)].to_owned()
}

fn json_len(bundle: &EvidenceBundle) -> usize {
    serde_json::to_string(bundle).map_or(usize::MAX, |text| text.len())
}
