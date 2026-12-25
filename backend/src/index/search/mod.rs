//! Candidate retrieval, lexical fallback, reranking, and hybrid fusion.

mod context;
mod hybrid;
mod lexical;
mod rank;

use super::vectors::Query;
use crate::api::{number, string, Error, Result};
use crate::index::{chunk_kind, Index};
use crate::workspace::{self, PathFilter, Repo};
use serde_json::{json, Value};

const DISABLED: Error = Error::new(
    501,
    "NOT_IMPLEMENTED",
    "vector search is disabled; use hybrid_search or grep",
);

/// Validate `repo` so a typo is reported rather than returning nothing.
fn scope<'a>(args: &'a Value, repos: &[Repo]) -> Result<&'a str> {
    let repo = string(args, "repo");

    if !repo.is_empty() {
        workspace::select(repos, repo)?;
    }

    Ok(repo)
}

impl Index {
    pub fn lexical(&self, args: &Value, repos: &[Repo]) -> Result<Value> {
        scope(args, repos)?;
        self.fuse(args, repos, number(args, "k", 8).min(64), vec![])
    }

    pub fn search(&self, args: &Value, repos: &[Repo], hybrid: bool) -> Result<Value> {
        let query = string(args, "query");
        if query.is_empty() {
            return Err(Error::new(400, "MISSING_QUERY", "missing query"));
        }

        let repo = scope(args, repos)?;
        let k = number(args, "k", if hybrid { 8 } else { 10 }).min(64);
        let filter = PathFilter::new(string(args, "path_glob"), true)?;
        let kind = chunk_kind(string(args, "kind"));
        let threshold = args["min_score"].as_f64().unwrap_or(0.0) as f32;

        let worker = self.worker.as_ref().ok_or(DISABLED)?;
        let vector = crate::sync::lock(worker).query(query)?;

        let Some(neighbors) = &self.neighbors else {
            return if hybrid {
                self.lexical(args, repos)
            } else {
                Ok(json!([]))
            };
        };

        let request = Query {
            vector: &vector,
            k,
            filtered: !repo.is_empty() || kind.is_some() || !string(args, "path_glob").is_empty(),
        };
        let mut candidates = neighbors.search(&request, |c| {
            (repo.is_empty() || repo == c.repo)
                && kind.is_none_or(|kind| kind == c.kind)
                && filter.matches(&c.path)
        })?;

        // A non-positive threshold keeps every neighbor, including dissimilar ones.
        if threshold > 0.0 {
            candidates.retain(|(score, _)| *score >= threshold);
        }
        rank::reorder(&mut candidates, query);

        let candidate_limit = if hybrid { (k * 2).min(64) } else { k };
        let hits = candidates
            .into_iter()
            .take(candidate_limit)
            .map(|(score, c)| {
                let mut hit = c.hit();
                hit["score"] = json!(score);
                hit
            })
            .collect();

        if hybrid {
            self.fuse(args, repos, k, hits)
        } else {
            Ok(Value::Array(hits))
        }
    }
}

#[cfg(test)]
mod tests;
