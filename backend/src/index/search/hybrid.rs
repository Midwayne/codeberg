//! Fuse reciprocal ranks while preserving the original dense similarity on each hit.

use super::lexical::{key, priority};
use crate::api::{number, string, Result};
use crate::index::Index;
use crate::workspace::Repo;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const RANK_OFFSET: usize = 61;
const LEXICAL_WEIGHT: f64 = 1.01;
const FILE_WEIGHT: f64 = 0.3;
const PER_FILE: usize = 3;

#[derive(Default)]
struct Scores {
    dense: f64,
    lexical: f64,
}

impl Scores {
    fn combined(&self, file: &Self) -> f64 {
        // Borrow evidence from siblings only when this hit lacks that signal.
        let signal = |own, shared| if own > 0.0 { own } else { shared * FILE_WEIGHT };

        signal(self.dense, file.dense) + signal(self.lexical, file.lexical)
    }
}

struct Candidate {
    hit: Value,
    scores: Scores,
    match_line: Option<usize>,
    boost: usize,
}

impl Candidate {
    fn dense((rank, hit): (usize, Value)) -> Self {
        Self {
            hit,
            scores: Scores {
                dense: 1.0 / (RANK_OFFSET + rank) as f64,
                lexical: 0.0,
            },
            match_line: None,
            boost: 0,
        }
    }

    fn lexical(hit: &Value, line: usize) -> Self {
        let snippet: String = string(hit, "text").chars().take(400).collect();

        Self {
            hit: json!({
                "id": 0,
                "score": 0,
                "repo": hit["repo"],
                "path": hit["path"],
                "start_line": line,
                "end_line": line,
                "symbol": "",
                "snippet": snippet,
            }),
            scores: Scores::default(),
            match_line: None,
            boost: 0,
        }
    }

    fn covers(&self, hit: &Value, line: usize) -> bool {
        let start = number(&self.hit, "start_line", 0);
        let end = number(&self.hit, "end_line", 0);

        key(&self.hit) == key(hit) && (start..=end).contains(&line)
    }

    fn record(&mut self, line: usize, rank: &mut usize) {
        if self.match_line.is_none() {
            self.match_line = Some(line);
            self.scores.lexical = LEXICAL_WEIGHT / (RANK_OFFSET + *rank) as f64;
            *rank += 1;
        }

        self.boost += 1;
    }

    fn result(&self, score: f64) -> Value {
        let mut item = json!({
            "hit": self.hit,
            "grep_boost": self.boost,
            "final_score": score,
        });

        if let Some(line) = self.match_line {
            item["match_line"] = json!(line);
        }

        item
    }
}

fn is_import(hit: &Value) -> bool {
    let text = string(hit, "text").trim_start();

    ["import ", "from ", "#include ", "package "]
        .iter()
        .any(|prefix| text.starts_with(prefix))
}

fn merge(hits: Vec<Value>, matches: &[Value], query: &str) -> Vec<Candidate> {
    let mut dense: Vec<_> = hits.into_iter().enumerate().map(Candidate::dense).collect();
    let mut lexical = Vec::new();
    let mut seen = HashSet::new();
    let mut rank = 0;
    let include_imports = query.contains("import") || query.contains("include");

    for hit in matches {
        if !include_imports && is_import(hit) && dense.iter().any(|item| key(&item.hit) == key(hit))
        {
            continue;
        }

        let line = number(hit, "line", 0);

        if let Some(item) = dense.iter_mut().find(|item| item.covers(hit, line)) {
            item.record(line, &mut rank);
        } else if seen.insert(key(hit)) {
            let mut item = Candidate::lexical(hit, line);
            item.record(line, &mut rank);
            lexical.push(item);
        }
    }

    dense.extend(lexical);
    dense
}

fn ranked(items: &[Candidate], query: &str, limit: usize) -> Vec<Value> {
    let mut files = HashMap::new();

    for item in items {
        let file = files.entry(key(&item.hit)).or_insert_with(Scores::default);
        file.dense = file.dense.max(item.scores.dense);
        file.lexical = file.lexical.max(item.scores.lexical);
    }

    let mut ranked: Vec<_> = items
        .iter()
        .map(|item| {
            let file = key(&item.hit);
            let weight = priority(file.1, query).1;
            let score = item.scores.combined(&files[&file]) * weight;

            (score, item)
        })
        .collect();

    ranked.sort_by(|left, right| right.0.total_cmp(&left.0));

    // Defer repeated files, keeping their original order to fill short pages.
    if ranked.len() > limit {
        let mut counts = HashMap::new();
        let (preferred, deferred): (Vec<_>, Vec<_>) = ranked.into_iter().partition(|(_, item)| {
            let count = counts.entry(key(&item.hit)).or_insert(0);
            *count += 1;

            *count <= PER_FILE
        });

        ranked = preferred;
        ranked.extend(deferred);
    }

    ranked
        .into_iter()
        .take(limit)
        .map(|(score, item)| item.result(score))
        .collect()
}

impl Index {
    pub(super) fn fuse(
        &self,
        args: &Value,
        repos: &[Repo],
        limit: usize,
        hits: Vec<Value>,
    ) -> Result<Value> {
        let query = string(args, "query").to_lowercase();
        let matches = self.matches(args, repos, (4 * limit).min(64))?;
        let candidates = merge(hits, &matches, &query);
        let mut results = ranked(&candidates, &query, limit);

        self.add_context(&mut results, repos);

        Ok(Value::Array(results))
    }
}
