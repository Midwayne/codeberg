use super::*;
use std::{
    fs,
    io::Read,
    path::{Component, Path},
    process::Command,
};

pub fn walk(root: &Path, repos: &[Repo], depth: Option<usize>) -> ignore::Walk {
    let nested: Vec<_> = repos
        .iter()
        .filter(|r| r.root != root && r.root.starts_with(root))
        .map(|r| r.root.clone())
        .collect();
    ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .max_depth(depth)
        .sort_by_file_path(Path::cmp)
        .filter_entry(move |e| {
            e.depth() == 0
                || (!e.path_is_symlink()
                    && !nested.iter().any(|p| p == e.path())
                    && !matches!(
                        e.file_name().to_str(),
                        Some(
                            ".git"
                                | "node_modules"
                                | "vendor"
                                | ".venv"
                                | "__pycache__"
                                | ".next"
                                | "dist"
                                | "build"
                                | "target"
                                | ".gradle"
                                | ".idea"
                                | ".terraform"
                        )
                    ))
        })
        .build()
}

fn resolve(root: &Path, path: &str) -> Result<PathBuf> {
    if Path::new(path)
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(FORBIDDEN);
    }
    let full = root.join(path).canonicalize()?;
    if !full.starts_with(root) {
        return Err(FORBIDDEN);
    }
    Ok(full)
}

pub fn read(path: &Path) -> Result<String> {
    const MAX: u64 = 4 * 1024 * 1024;
    if !path.is_file() {
        return Err(INVALID);
    }
    let mut data = String::new();
    fs::File::open(path)?
        .take(MAX + 1)
        .read_to_string(&mut data)?;
    if data.len() as u64 > MAX {
        return Err(INVALID);
    }
    Ok(data)
}

pub fn run(repos: &[Repo], name: &str, a: &Value) -> Result<Value> {
    let repo = match (string(a, "repo"), repos) {
        ("" | "root", [r]) => r,
        ("" | "root", _) => return Err(MISSING),
        (key, _) => repos.iter().find(|r| r.key == key).ok_or(MISSING)?,
    };
    let rel = string(a, "path");
    let path = resolve(&repo.root, rel)?;
    match name {
        "grep" | "glob" => scan(repos, repo, name, a),
        "tree" | "list_dir" => {
            if !path.is_dir() {
                return Err(INVALID);
            }
            let list = name == "list_dir";
            let depth = if list { 1 } else { number(a, "max_depth", 3) };
            let mut result = vec![];
            for entry in walk(&path, repos, Some(depth)).skip(1).take(2000) {
                let e = entry.map_err(|_| Error(500, "IO_ERROR"))?;
                let dir = e.path().is_dir();
                result.push(if list{json!({"name":e.file_name().to_string_lossy(),"is_dir":dir})}
 else{json!({"path":e.path().strip_prefix(&repo.root).unwrap(),"depth":e.depth(),"is_dir":dir})});
            }
            Ok(Value::Array(result))
        }
        "git_log" | "git_blame" => git(repo, name, a),
        _ => text(&read(&path)?, name, a),
    }
}

fn text(data: &str, name: &str, a: &Value) -> Result<Value> {
    let lines: Vec<_> = data.split_terminator('\n').collect();
    let n = number(a, "lines", 20).min(lines.len());
    match name {
        "wc" => Ok(
            json!({"bytes":data.len(),"words":data.split_whitespace().count(),"lines":lines.len()}),
        ),
        "head" | "tail" => {
            let from = if name == "head" { 0 } else { lines.len() - n };
            Ok(json!({"content":lines[from..from+n].join("\n"),"lines":n}))
        }
        "read_file" => {
            let total = lines.len() + usize::from(data.is_empty() || data.ends_with('\n'));
            let start = number(a, "start_line", 1).min(total);
            let end = number(a, "end_line", total).clamp(start, total);
            let content = data
                .split('\n')
                .skip(start - 1)
                .take(end - start + 1)
                .collect::<Vec<_>>()
                .join("\n");
            let cut = content.floor_char_boundary(65536.min(content.len()));
            let mut result = json!({"content":&content[..cut],"start_line":start,"end_line":end,"total_lines":total});
            if cut < content.len() {
                result["truncated"] = json!(true)
            }
            Ok(result)
        }
        _ => Err(MISSING),
    }
}

fn scan(repos: &[Repo], repo: &Repo, name: &str, a: &Value) -> Result<Value> {
    let grep = name == "grep";
    let limit = number(a, "limit", if grep { 200 } else { 500 });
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
        if !filter.is_match(path) && (glob.contains('/') || !filter.is_match(e.file_name())) {
            continue;
        }
        if let Some(re) = &re {
            let Ok(data) = read(e.path()) else { continue };
            for (i, line) in data.lines().enumerate() {
                if line.len() <= 512 && re.is_match(line) {
                    hits.push(json!({"repo":repo.key,"path":path,"line":i+1,"text":line}));
                    if hits.len() == limit {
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

fn git(repo: &Repo, name: &str, a: &Value) -> Result<Value> {
    let mut cmd = Command::new("git");
    cmd.current_dir(&repo.root)
        .args(["--no-pager", "--literal-pathspecs"]);
    let path = string(a, "path");
    if name == "git_log" {
        cmd.args([
            "log",
            "--no-color",
            "--date=short",
            "--format=%H%x1f%an%x1f%ad%x1f%s",
        ])
        .arg(format!("-{}", number(a, "limit", 20).min(200)));
    } else {
        if path.is_empty() {
            return Err(INVALID);
        }
        cmd.arg("blame");
        let start = number(a, "start_line", 0);
        let end = number(a, "end_line", 0);
        if start > 0 {
            cmd.arg("-L").arg(if end >= start {
                format!("{start},{end}")
            } else {
                start.to_string()
            });
        }
    }
    if !path.is_empty() {
        cmd.arg("--").arg(path);
    }
    let output = cmd.output()?;
    if !output.status.success() {
        return Err(Error(500, "IO_ERROR"));
    }
    let data = String::from_utf8_lossy(&output.stdout);
    if name == "git_blame" {
        let cut = data.floor_char_boundary(data.len().min(128 * 1024));
        return Ok(json!({"blame":&data[..cut],"truncated":cut<data.len()}));
    }
    Ok(Value::Array(data.lines().filter_map(|line|{
 let mut fields=line.splitn(4,'\x1f');
 Some(json!({"hash":fields.next()?,"author":fields.next()?,"date":fields.next()?,"subject":fields.next()?}))
 }).collect()))
}
