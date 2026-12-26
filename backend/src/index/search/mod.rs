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

/// Lexical candidates fetched for a page of `k` results.
fn lexical_limit(k: usize) -> usize {
    (4 * k).min(64)
}

impl Index {
    pub fn lexical(&self, args: &Value, repos: &[Repo]) -> Result<Value> {
        scope(args, repos)?;

        let k = number(args, "k", 8).min(64);
        let matches = self.matches(args, repos, lexical_limit(k))?;

        self.fuse(args, repos, k, Vec::new(), &matches)
    }

    /// Vector search, fused with lexical matches for `hybrid`. Hybrid search
    /// greps while the query is embedded, so it costs the slower of the two.
    pub fn search(&self, args: &Value, repos: &[Repo], hybrid: bool) -> Result<Value> {
        let query = string(args, "query");
        if query.is_empty() {
            return Err(Error::new(400, "MISSING_QUERY", "missing query"));
        }

        scope(args, repos)?;
        let k = number(args, "k", if hybrid { 8 } else { 10 }).min(64);

        if !hybrid {
            return Ok(Value::Array(
                self.dense(args, query, k, k, &[])?.unwrap_or_default(),
            ));
        }

        let roots = workspace::search_roots(repos, string(args, "repo"))?;
        let (hits, matches) = std::thread::scope(|scope| {
            let lexical = scope.spawn(|| self.matches(args, repos, lexical_limit(k)));
            let hits = self.dense(args, query, k, (k * 2).min(64), &roots);

            let matches = lexical
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            (hits, matches)
        });

        // Without a vector index yet, hybrid search is lexical only.
        let hits = hits?.unwrap_or_default();
        self.fuse(args, repos, k, hits, &matches?)
    }

    /// Up to `limit` nearest chunks, reranked; `None` before vectors exist.
    fn dense(
        &self,
        args: &Value,
        query: &str,
        k: usize,
        limit: usize,
        roots: &[&Repo],
    ) -> Result<Option<Vec<Value>>> {
        let repo = string(args, "repo");
        let filter = PathFilter::new(string(args, "path_glob"), true)?;
        let kind = chunk_kind(string(args, "kind"));
        let threshold = args["min_score"].as_f64().unwrap_or(0.0) as f32;

        let embedder = self.worker.as_ref().ok_or(DISABLED)?;
        let vector = embedder.query(query)?;

        let Some(neighbors) = &self.neighbors else {
            return Ok(None);
        };

        let request = Query {
            vector: &vector,
            k,
            filtered: !repo.is_empty() || kind.is_some() || !string(args, "path_glob").is_empty(),
        };
        let mut candidates = neighbors.search(&request, |c| {
            (repo.is_empty()
                || *repo == *c.repo
                || roots.iter().any(|root| root.key == c.repo.as_ref()))
                && kind.is_none_or(|kind| kind == c.kind)
                && filter.matches(&c.path)
        })?;

        // A non-positive threshold keeps every neighbor, including dissimilar ones.
        if threshold > 0.0 {
            candidates.retain(|(score, _)| *score >= threshold);
        }
        rank::reorder(&mut candidates, query);

        let hits = candidates
            .into_iter()
            .take(limit)
            .map(|(score, c)| {
                let mut hit = c.hit();
                hit["score"] = json!(score);
                hit
            })
            .collect();

        Ok(Some(hits))
    }
}

#[cfg(test)]
mod tests;
