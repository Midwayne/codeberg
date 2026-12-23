use crate::api::{number, string, Result, INVALID};
use crate::workspace::{read, walk, Repo};
use serde_json::{json, Value};

pub(super) fn run(repos: &[Repo], repo: &Repo, name: &str, a: &Value) -> Result<Value> {
    let grep = name == "grep";
    let max = if grep { 200 } else { 500 };
    let limit = number(a, "limit", max).min(max);
    let pattern = string(a, "pattern");
    if pattern.is_empty() {
        return Err(INVALID);
    }
    let glob = if grep {
        string(a, "path_glob")
    } else {
        pattern
    };
    let filter = globset::GlobBuilder::new(if glob.is_empty() { "**" } else { glob })
        .literal_separator(true)
        .build()
        .map_err(|_| INVALID)?
        .compile_matcher();
    let re = if grep {
        let expr = if a["literal"] == true {
            regex::escape(pattern)
        } else {
            pattern.to_owned()
        };
        Some(regex::Regex::new(&expr).map_err(|_| INVALID)?)
    } else {
        None
    };
    let mut hits = vec![];
    for e in walk(&repo.root, repos, None)
        .flatten()
        .filter(|e| e.path().is_file())
    {
        let path = e.path().strip_prefix(&repo.root).unwrap();
        if !filter.is_match(path)
            && (!grep || glob.contains('/') || !filter.is_match(e.file_name()))
        {
            continue;
        }
        if let Some(re) = &re {
            let Ok(data) = read(e.path()) else { continue };
            let initial = hits.len();
            for (i, line) in data.lines().enumerate() {
                if line.len() <= 512 && re.is_match(line) {
                    hits.push(json!({"repo":repo.key,"path":path,"line":i+1,"text":line}));
                    if hits.len() == limit || hits.len() - initial >= number(a, "per_file", limit) {
                        break;
                    }
                }
            }
        } else {
            hits.push(json!({"repo":repo.key,"path":path}))
        }
        if hits.len() == limit {
            break;
        }
    }
    Ok(Value::Array(hits))
}
