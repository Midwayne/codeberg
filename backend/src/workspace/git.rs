//! Read-only Git history tools and the bounded runner other tools share.

use super::{child, paths};
use crate::api::{number, string, Error, Result, INVALID};
use crate::workspace::Repo;
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BLAME_BYTES: usize = 128 * 1024;

/// Run git with a 30 s deadline. Failures carry git's own explanation.
pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let process = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let command = subcommand(args);
    let (status, stdout, stderr) =
        child::output(process, Instant::now() + TIMEOUT).ok_or_else(|| {
            Error::new(504, "TIMEOUT", "timeout")
                .with(format!("git {command}: timed out after 30s"))
        })?;

    if !status.success() {
        let detail = String::from_utf8_lossy(&stderr);
        let detail = detail.trim();
        let message = if detail.is_empty() {
            format!("git {command}: {status}")
        } else {
            format!("git {command}: {detail}")
        };

        return Err(Error::new(500, "GIT_ERROR", "git failed").with(message));
    }

    Ok(String::from_utf8_lossy(&stdout).into_owned())
}

/// The git subcommand, skipping global options such as `-c key=value`.
fn subcommand<'a>(args: &[&'a str]) -> &'a str {
    let mut args = args.iter();

    while let Some(&arg) = args.next() {
        match arg {
            "-c" => {
                args.next();
            }
            option if option.starts_with('-') => {}
            command => return command,
        }
    }

    ""
}

pub(super) fn run(repo: &Repo, name: &str, args: &Value) -> Result<Value> {
    // History may name deleted or renamed files, so the path need not exist.
    let path = paths::relative(string(args, "path"))?;
    let path = path.to_string_lossy();

    if name == "git_blame" {
        return blame(repo, &path, args);
    }

    let count = format!("--max-count={}", number(args, "limit", 20).min(200));
    let mut command = vec![
        "--no-pager",
        "--literal-pathspecs",
        "log",
        "--no-color",
        "--date=short",
        "--format=%H%x1f%an%x1f%ad%x1f%s",
        &count,
    ];

    if !path.is_empty() {
        command.extend(["--", &path]);
    }

    let data = git(&repo.root, &command)?;
    Ok(Value::Array(data.lines().filter_map(log_entry).collect()))
}

fn blame(repo: &Repo, path: &str, args: &Value) -> Result<Value> {
    if path.is_empty() {
        return Err(INVALID.with("git_blame requires a file path"));
    }

    let start = number(args, "start_line", 0);
    let end = number(args, "end_line", 0);
    let span = match (start, end) {
        (0, _) => None,
        (start, end) if end >= start => Some(format!("{start},{end}")),
        (start, _) => Some(start.to_string()),
    };

    let mut command = vec!["--no-pager", "--literal-pathspecs", "blame"];
    if let Some(span) = &span {
        command.extend(["-L", span]);
    }
    command.extend(["--", path]);

    let data = git(&repo.root, &command)?;
    let cut = data.floor_char_boundary(data.len().min(MAX_BLAME_BYTES));

    Ok(json!({
        "blame": &data[..cut],
        "truncated": cut < data.len(),
    }))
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
