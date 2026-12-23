use crate::api::{number, string, Result};
use crate::index::Index;
use crate::workspace::{self, Repo};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::collections::HashSet;

fn pattern(query: &str) -> Option<String> {
    const STOP: &str =
        "the a an is are was where how what which does do in of to for and or with from by on at";
    let mut best = "";
    let mut code = "";
    for raw in query.split_whitespace() {
        let word = raw.trim_matches(|c| ".,;:!?\"'()[]{}".contains(c));
        if word.len() < 3
            || STOP
                .split_whitespace()
                .any(|s| s.eq_ignore_ascii_case(word))
        {
            continue;
        }
        if word.len() > best.len() {
            best = word
        }
        if word.len() > code.len()
            && (word.contains(['_', '-'])
                || word.chars().any(|c| c.is_ascii_digit())
                || word.chars().skip(1).any(|c| c.is_ascii_uppercase()))
        {
            code = word
        }
    }
    if best.is_empty() {
        return None;
    }
    let term = if code.is_empty() { best } else { code };
    let boundary = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            r"\b"
        } else {
            ""
        }
    };
    Some(format!(
        "(?i){}{}{}",
        boundary(term.chars().next()?),
        regex::escape(term),
        boundary(term.chars().next_back()?)
    ))
}

fn priority(path: &str, query: &str) -> (u8, f64) {
    let p = format!("/{}", path.to_lowercase());
    let request = query
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| {
            matches!(
                *w,
                "test" | "tests" | "spec" | "specs" | "generated" | "build"
            )
        })
        .unwrap_or("");
    if ["/build/", "/generated/", "/target/", "/node_modules/"]
        .iter()
        .any(|d| p.contains(d))
    {
        return if matches!(request, "generated" | "build") {
            (0, 1.05)
        } else {
            (3, 0.9)
        };
    }
    if p.contains("/tests/")
        || p.contains("/test/")
        || p.ends_with("_test.go")
        || p.ends_with(".spec.ts")
    {
        return if matches!(request, "test" | "tests" | "spec" | "specs") {
            (0, 1.05)
        } else {
            (2, 0.85)
        };
    }
    (1, 1.0)
}

fn key(v: &Value) -> (&str, &str) {
    (string(v, "repo"), string(v, "path"))
}

struct Candidate {
    hit: Value,
    dense: f64,
    lexical: f64,
    line: usize,
    boost: usize,
}

impl Index {
    fn matches(&self, a: &Value, repos: &[Repo], limit: usize) -> Result<Vec<Value>> {
        let query = string(a, "query");
        let Some(expr) = pattern(query) else {
            return Ok(vec![]);
        };
        let roots: Vec<_> = repos
            .iter()
            .filter(|r| string(a, "repo").is_empty() || r.key == string(a, "repo"))
            .collect();
        let quota = (limit / roots.len().max(1)).max(1);
        let mut found = vec![];
        for repo in roots {
            let opts = json!({"repo":repo.key,"pattern":expr,"path_glob":string(a,"path_glob"),"limit":quota,"per_file":2});
            let Value::Array(lines) = workspace::run(repos, "grep", &opts)? else {
                continue;
            };
            for m in lines {
                let line = number(&m, "line", 0);
                let kind = string(a, "kind");
                if !kind.is_empty()
                    && !self
                        .files
                        .get(&repo.root.join(string(&m, "path")))
                        .is_some_and(|f| {
                            f.chunks.iter().any(|c| {
                                c.kind == kind && (c.start_line..=c.end_line).contains(&line)
                            })
                        })
                {
                    continue;
                }
                found.push(m);
                if found.len() >= limit {
                    break;
                }
            }
            if found.len() >= limit {
                break;
            }
        }
        found.sort_by(|x, y| {
            priority(key(x).1, query)
                .0
                .cmp(&priority(key(y).1, query).0)
                .then_with(|| key(x).cmp(&key(y)))
                .then_with(|| number(x, "line", 0).cmp(&number(y, "line", 0)))
        });
        Ok(found)
    }

    pub(super) fn fuse(
        &self,
        a: &Value,
        repos: &[Repo],
        k: usize,
        hits: Vec<Value>,
    ) -> Result<Value> {
        let query = string(a, "query").to_lowercase();
        let matches = self.matches(a, repos, (4 * k).min(64))?;
        let mut candidates: Vec<_> = hits
            .into_iter()
            .enumerate()
            .map(|(i, hit)| Candidate {
                hit,
                dense: 1.0 / (61 + i) as f64,
                lexical: 0.0,
                line: 0,
                boost: 0,
            })
            .collect();
        add_matches(&mut candidates, &matches, &query);
        let mut ranked = score(candidates, &query);
        ranked.sort_by(|x, y| {
            y["final_score"]
                .as_f64()
                .unwrap()
                .total_cmp(&x["final_score"].as_f64().unwrap())
        });
        if ranked.len() > k {
            let mut counts = HashMap::new();
            let mut deferred = vec![];
            ranked.retain(|item| {
                let (r, p) = key(&item["hit"]);
                let n = counts.entry((r.to_owned(), p.to_owned())).or_insert(0);
                *n += 1;
                if *n > 3 {
                    deferred.push(item.clone());
                    false
                } else {
                    true
                }
            });
            ranked.extend(deferred);
            ranked.truncate(k);
        }
        let mut budget = 6000;
        for item in ranked.iter_mut().take(3) {
            if budget == 0 {
                break;
            }
            budget -= self
                .enrich(item, repos, budget.min(2500))
                .unwrap_or_default();
        }
        Ok(Value::Array(ranked))
    }

    fn enrich(&self, item: &mut Value, repos: &[Repo], cap: usize) -> Result<usize> {
        let hit = &item["hit"];
        let line = number(hit, "start_line", 1);
        let detail = if hit["id"] == 0 {
            workspace::run(
                repos,
                "read_file",
                &json!({"repo":hit["repo"],"path":hit["path"],"start_line":line.saturating_sub(4).max(1),"end_line":line+4}),
            )?
        } else {
            self.query("get_chunk", hit)?
        };
        let start = number(&detail, "start_line", line);
        let body = detail["body"]
            .as_str()
            .unwrap_or_else(|| string(&detail, "content"));
        let before = number(item, "match_line", line).saturating_sub(start);
        let offset: usize = body
            .split_inclusive('\n')
            .take(before)
            .map(|l| l.chars().count())
            .sum();
        let len = body.chars().count();
        let from = offset.saturating_sub(cap / 3).min(len.saturating_sub(cap));
        let first = start + body.chars().take(from).filter(|&c| c == '\n').count();
        let context: String = body.chars().skip(from).take(cap).collect();
        item["context_start_line"] = json!(first);
        item["context_end_line"] = json!(first + context.matches('\n').count());
        item["context"] = json!(context);
        if len > cap || detail["truncated"] == true {
            item["context_truncated"] = json!(true)
        }
        Ok(len.min(cap))
    }
}

fn add_matches(items: &mut Vec<Candidate>, matches: &[Value], query: &str) {
    let mut rank = 0;
    let mut seen = HashSet::new();
    for m in matches {
        let line = number(m, "line", 0);
        let text = string(m, "text");
        if !query.contains("import")
            && !query.contains("include")
            && ["import ", "from ", "#include ", "package "]
                .iter()
                .any(|s| text.trim_start().starts_with(s))
            && items.iter().any(|c| c.dense > 0.0 && key(&c.hit) == key(m))
        {
            continue;
        }
        let weight = 1.01 / (61 + rank) as f64;
        if let Some(c) = items.iter_mut().find(|c| {
            c.dense > 0.0
                && key(&c.hit) == key(m)
                && (number(&c.hit, "start_line", 0)..=number(&c.hit, "end_line", 0)).contains(&line)
        }) {
            if c.boost == 0 {
                c.line = line;
                c.lexical = weight;
                rank += 1
            }
            c.boost += 1;
        } else if seen.insert(key(m)) {
            let hit = json!({"id":0,"score":0,"repo":m["repo"],"path":m["path"],"start_line":line,"end_line":line,"symbol":"","snippet":text.chars().take(400).collect::<String>()});
            items.push(Candidate {
                hit,
                dense: 0.0,
                lexical: weight,
                line,
                boost: 1,
            });
            rank += 1;
        }
    }
}

fn score(items: Vec<Candidate>, query: &str) -> Vec<Value> {
    let mut files = HashMap::new();
    for c in &items {
        let entry = files.entry(key(&c.hit)).or_insert((0.0_f64, 0.0_f64));
        entry.0 = entry.0.max(c.dense);
        entry.1 = entry.1.max(c.lexical);
    }
    items
        .iter()
        .map(|c| {
            let file = files[&key(&c.hit)];
            let dense = if c.dense > 0.0 { c.dense } else { file.0 * 0.3 };
            let lexical = if c.lexical > 0.0 {
                c.lexical
            } else {
                file.1 * 0.3
            };
            let weight = priority(key(&c.hit).1, query).1;
            let mut item =
                json!({"hit":c.hit,"grep_boost":c.boost,"final_score":(dense+lexical)*weight});
            if c.line != 0 {
                item["match_line"] = json!(c.line)
            }
            item
        })
        .collect()
}
