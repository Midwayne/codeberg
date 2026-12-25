use crate::api::{number, string, Error, Result, INVALID};
use crate::workspace::Repo;
use serde_json::{json, Value};
use std::process::Command;

pub(super) fn run(repo: &Repo, name: &str, args: &Value) -> Result<Value> {
    let mut cmd = Command::new("git");
    cmd.current_dir(&repo.root)
        .args(["--no-pager", "--literal-pathspecs"]);

    let path = string(args, "path");

    if name == "git_log" {
        cmd.args([
            "log",
            "--no-color",
            "--date=short",
            "--format=%H%x1f%an%x1f%ad%x1f%s",
        ])
        .arg(format!("-{}", number(args, "limit", 20).min(200)));
    } else {
        if path.is_empty() {
            return Err(INVALID);
        }
        cmd.arg("blame");
        let start = number(args, "start_line", 0);
        let end = number(args, "end_line", 0);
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
        return Ok(json!({
            "blame": &data[..cut],
            "truncated": cut < data.len(),
        }));
    }

    Ok(Value::Array(data.lines().filter_map(log_entry).collect()))
}

fn log_entry(line: &str) -> Option<Value> {
    let mut fields = line.splitn(4, '\x1f');

    Some(json!({
        "hash": fields.next()?,
        "author": fields.next()?,
        "date": fields.next()?,
        "subject": fields.next()?,
    }))
}
