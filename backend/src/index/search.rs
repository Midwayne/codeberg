mod rank;
use super::*;

impl Index {
    pub fn search(&self, a: &Value, repos: &[Repo], hybrid: bool) -> Result<Value> {
        let query = string(a, "query");
        if query.is_empty() {
            return Err(Error(400, "MISSING_QUERY"));
        }
        let k = number(a, "k", if hybrid { 8 } else { 10 }).min(64);
        let worker = self.worker.as_ref().ok_or(Error(501, "NOT_IMPLEMENTED"))?;
        let vector = worker.lock().unwrap().embed(query, true)?;
        let repo = string(a, "repo");
        let kind = string(a, "kind");
        let threshold = a["min_score"].as_f64().unwrap_or(0.0) as f32;
        let pattern = string(a, "path_glob");
        let glob = globset::GlobBuilder::new(if pattern.is_empty() { "**" } else { pattern })
            .literal_separator(true)
            .build()
            .map_err(|_| INVALID)?
            .compile_matcher();
        let mut candidates = vec![];
        for c in self.files.values().flat_map(|f| &f.chunks) {
            if (!repo.is_empty() && repo != c.repo) || (!kind.is_empty() && kind != c.kind) {
                continue;
            }
            if !glob.is_match(&c.path)
                && (pattern.contains('/') || !glob.is_match(c.path.file_name().unwrap()))
            {
                continue;
            }
            let score = vector
                .iter()
                .zip(c.vector.iter())
                .map(|(x, y)| x * y)
                .sum::<f32>();
            if score >= threshold {
                candidates.push((score, c))
            }
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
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

    fn fuse(&self, a: &Value, repos: &[Repo], k: usize, hits: Vec<Value>) -> Result<Value> {
        let mut ranked: Vec<_> = hits
            .into_iter()
            .enumerate()
            .map(|(rank, hit)| {
                json!({
                "hit":hit,"grep_boost":0,"final_score":1.0/(61+rank) as f64
                })
            })
            .collect();
        let pattern = string(a, "query")
            .split_whitespace()
            .map(regex::escape)
            .collect::<Vec<_>>()
            .join("|");
        let mut rank = 0;
        for r in repos
            .iter()
            .filter(|r| string(a, "repo").is_empty() || r.key == string(a, "repo"))
        {
            if pattern.is_empty() {
                break;
            }
            let opts = json!({"repo":r.key,"pattern":format!("(?i){pattern}"),"path_glob":string(a,"path_glob"),"limit":(4*k).min(64)});
            let found = files::run(repos, "grep", &opts)?;
            for m in found.as_array().unwrap() {
                let line = number(m, "line", 0);
                let path = string(m, "path");
                let kind = string(a, "kind");
                if !kind.is_empty()
                    && !self.files.get(&r.root.join(path)).is_some_and(|f| {
                        f.chunks
                            .iter()
                            .any(|c| c.kind == kind && (c.start_line..=c.end_line).contains(&line))
                    })
                {
                    continue;
                }
                let weight = 1.0 / (61 + rank) as f64;
                rank += 1;
                if let Some(item) = ranked.iter_mut().find(|item| {
                    let h = &item["hit"];
                    h["repo"] == r.key
                        && h["path"] == path
                        && (number(h, "start_line", 0)..=number(h, "end_line", 0)).contains(&line)
                }) {
                    if item["grep_boost"] == 0 {
                        item["final_score"] = json!(item["final_score"].as_f64().unwrap() + weight);
                        item["match_line"] = json!(line);
                    }
                    item["grep_boost"] = json!(number(item, "grep_boost", 0) + 1);
                } else {
                    ranked.push(json!({
 "hit":{"repo":r.key,"path":path,"start_line":line,"end_line":line,"symbol":"","snippet":m["text"],"id":0,"score":0},
 "grep_boost":1,"match_line":line,"final_score":weight
 }));
                }
            }
        }
        ranked.sort_by(|x, y| {
            y["final_score"]
                .as_f64()
                .unwrap()
                .total_cmp(&x["final_score"].as_f64().unwrap())
        });
        ranked.truncate(k);
        Ok(Value::Array(ranked))
    }
}
