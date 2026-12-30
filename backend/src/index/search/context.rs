//! Add bounded excerpts after ranking so lower-ranked hits cannot exhaust the budget.

use crate::api::{number, string, Result};
use crate::index::Index;
use crate::workspace::{self, Repo};
use serde_json::{json, Value};

const TOTAL_CHARS: usize = 6000;
const PER_HIT_CHARS: usize = 2500;
const MAX_EXCERPTS: usize = 3;

impl Index {
    pub(super) fn add_context(&self, results: &mut [Value], repos: &[Repo]) {
        let mut remaining = TOTAL_CHARS;

        for item in results.iter_mut().take(MAX_EXCERPTS) {
            if remaining == 0 {
                break;
            }

            // A file can disappear between the lexical search and this read.
            if let Ok(detail) = self.context_source(&item["hit"], repos) {
                remaining -= excerpt(item, &detail, remaining.min(PER_HIT_CHARS));
            }
        }
    }

    fn context_source(&self, hit: &Value, repos: &[Repo]) -> Result<Value> {
        if hit["id"] != 0 {
            return self.query("get_chunk", hit);
        }

        let line = number(hit, "start_line", 1);
        let args = json!({
            "repo": hit["repo"],
            "path": hit["path"],
            "start_line": line.saturating_sub(4).max(1),
            "end_line": line + 4,
        });

        workspace::run(repos, "read_file", &args, None)
    }
}

fn excerpt(item: &mut Value, detail: &Value, cap: usize) -> usize {
    let line = number(&item["hit"], "start_line", 1);
    let start = number(detail, "start_line", line);
    let body = detail["body"]
        .as_str()
        .unwrap_or_else(|| string(detail, "content"));

    // Leave a third of the window before the match, shifting back near EOF.
    let before = number(item, "match_line", line).saturating_sub(start);
    let offset: usize = body
        .split_inclusive('\n')
        .take(before)
        .map(|line| line.chars().count())
        .sum();
    let length = body.chars().count();
    let from = offset
        .saturating_sub(cap / 3)
        .min(length.saturating_sub(cap));

    let first = start + body.chars().take(from).filter(|&c| c == '\n').count();
    let context: String = body.chars().skip(from).take(cap).collect();

    item["context_start_line"] = json!(first);
    item["context_end_line"] = json!(first + context.matches('\n').count());
    item["context"] = Value::String(context);

    if length > cap || detail["truncated"] == true {
        item["context_truncated"] = json!(true);
    }

    length.min(cap)
}
