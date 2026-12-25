//! Candidate retrieval, lexical fallback, reranking, and hybrid fusion.

mod context;
mod hybrid;
mod lexical;
mod rank;

use crate::api::{number, string, Error, Result};
use crate::index::Index;
use crate::workspace::Repo;
use serde_json::{json, Value};

impl Index {
    pub fn lexical(&self, args: &Value, repos: &[Repo]) -> Result<Value> {
        self.fuse(args, repos, number(args, "k", 8).min(64), vec![])
    }

    pub fn search(&self, args: &Value, repos: &[Repo], hybrid: bool) -> Result<Value> {
        let query = string(args, "query");
        if query.is_empty() {
            return Err(Error(400, "MISSING_QUERY"));
        }

        let k = number(args, "k", if hybrid { 8 } else { 10 }).min(64);
        let filter = crate::workspace::path_filter(string(args, "path_glob"), true)?;
        let worker = self.worker.as_ref().ok_or(Error(501, "NOT_IMPLEMENTED"))?;
        let vector = worker.lock().unwrap().query(query)?;

        let repo = string(args, "repo");
        let kind = string(args, "kind");
        let threshold = args["min_score"].as_f64().unwrap_or(0.0) as f32;

        let Some(neighbors) = &self.neighbors else {
            return if hybrid {
                self.lexical(args, repos)
            } else {
                Ok(json!([]))
            };
        };

        let mut candidates = neighbors.search(&vector, |c| {
            (repo.is_empty() || repo == c.repo)
                && (kind.is_empty() || kind == c.kind)
                && filter(&c.path)
        })?;
        candidates.retain(|(score, _)| *score >= threshold);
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
