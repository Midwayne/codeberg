//! Candidate retrieval, lexical fallback, reranking, and hybrid fusion.
mod hybrid;
mod rank;
use crate::api::{number, string, Error, Result};
use crate::index::Index;
use crate::workspace::Repo;
use serde_json::{json, Value};

impl Index {
    pub fn lexical(&self, a: &Value, repos: &[Repo]) -> Result<Value> {
        self.fuse(a, repos, number(a, "k", 8).min(64), vec![])
    }
    pub fn search(&self, a: &Value, repos: &[Repo], hybrid: bool) -> Result<Value> {
        let query = string(a, "query");
        if query.is_empty() {
            return Err(Error(400, "MISSING_QUERY"));
        }
        let k = number(a, "k", if hybrid { 8 } else { 10 }).min(64);
        let filter = crate::workspace::path_filter(string(a, "path_glob"), true)?;
        let worker = self.worker.as_ref().ok_or(Error(501, "NOT_IMPLEMENTED"))?;
        let vector = worker.lock().unwrap().embed(query, true)?;
        let repo = string(a, "repo");
        let kind = string(a, "kind");
        let threshold = a["min_score"].as_f64().unwrap_or(0.0) as f32;
        let Some(neighbors) = &self.neighbors else {
            return if hybrid {
                self.lexical(a, repos)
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
        let hits = candidates
            .into_iter()
            .take(if hybrid { (k * 2).min(64) } else { k })
            .map(|(score, c)| {
                let mut hit = c.hit();
                hit["score"] = json!(score);
                hit
            })
            .collect();
        if hybrid {
            self.fuse(a, repos, k, hits)
        } else {
            Ok(Value::Array(hits))
        }
    }
}

#[cfg(test)]
mod tests;
