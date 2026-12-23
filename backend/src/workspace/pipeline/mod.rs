mod filters;
mod sed;
use crate::api::{string, Error, Result, INVALID};
use crate::workspace::Repo;
use serde_json::{json, Value};
use std::path::Path;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const UNSAFE: Error = Error(400, "UNSAFE_PIPE");
const BAD_SED: Error = Error(400, "UNSAFE_SED");
const MAX: usize = 256 * 1024;

fn stages(command: &str) -> Result<Vec<Vec<String>>> {
    if command.len() > 8192 || command.contains(['\n', '\r', '\0']) {
        return Err(UNSAFE);
    }
    let mut out = vec![];
    let mut stage = vec![];
    let mut token = String::new();
    let mut present = false;
    let mut quote = None;
    let mut chars = command.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(delim) = quote {
            if ch == delim {
                quote = None
            } else if delim == '"' && ch == '\\' && matches!(chars.peek(), Some('"' | '\\')) {
                token.push(chars.next().unwrap())
            } else {
                token.push(ch)
            }
        } else if matches!(ch, '\'' | '"') {
            present = true;
            quote = Some(ch)
        } else if ch.is_whitespace() || ch == '|' {
            if present {
                stage.push(std::mem::take(&mut token));
                present = false;
            }
            if ch == '|' {
                if stage.is_empty() || out.len() >= 15 {
                    return Err(UNSAFE);
                }
                out.push(std::mem::take(&mut stage));
            }
        } else if ";&><$`{}()".contains(ch) {
            return Err(UNSAFE);
        } else {
            present = true;
            token.push(if ch == '\\' {
                chars.next().ok_or(UNSAFE)?
            } else {
                ch
            })
        }
    }
    if present {
        stage.push(token)
    }
    if quote.is_some() || stage.is_empty() {
        return Err(UNSAFE);
    }
    out.push(stage);
    Ok(out)
}

// All operands have been separated from flags. Only rg and grep may walk
// directories. Filters receive bytes on stdin, never a caller-supplied filename.
fn execute(
    cmd: &str,
    args: &[String],
    root: &Path,
    input: Vec<u8>,
    first: bool,
    deadline: Instant,
) -> Result<(Vec<u8>, i32)> {
    // Relative PATH entries could resolve to executables in an indexed repository.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let absolute = std::env::split_paths(&path).filter(|p| p.is_absolute());
    let mut child = Command::new(cmd)
        .args(args)
        .current_dir(root)
        .env_clear()
        .env("PATH", std::env::join_paths(absolute).map_err(|_| INVALID)?)
        .env("LC_ALL", "C")
        .stdin(
            if matches!(cmd, "rg" | "grep") && input.is_empty() && first {
                Stdio::null()
            } else {
                Stdio::piped()
            },
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdout = child.stdout.take().unwrap();
    let stdin = child.stdin.take();
    thread::scope(|scope| {
        scope.spawn(move || {
            if let Some(mut stream) = stdin {
                let _ = stream.write_all(&input);
            }
        });
        let reader = scope.spawn(move || {
            let mut bytes = Vec::new();
            stdout
                .by_ref()
                .take(MAX as u64 + 1)
                .read_to_end(&mut bytes)?;
            std::io::copy(&mut stdout, &mut std::io::sink())?;
            Ok::<_, std::io::Error>(bytes)
        });
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return Ok((
                        reader.join().map_err(|_| INVALID)??,
                        status.code().unwrap_or(-1),
                    ))
                }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Error(504, "TIMEOUT"));
                }
            }
        }
    })
}

pub(super) fn run(repo: &Repo, a: &Value) -> Result<Value> {
    let command = string(a, "command");
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut stdout = vec![];
    let mut codes = vec![];
    let mut truncated = false;
    for (i, stage) in stages(command)?.into_iter().enumerate() {
        let (cmd, args) = stage.split_first().ok_or(UNSAFE)?;
        let flags = filters::parse(repo, cmd, args, i == 0, &mut stdout)?;
        let (mut next, code) = execute(cmd, &flags, &repo.root, stdout, i == 0, deadline)?;
        if next.len() > MAX {
            truncated = true;
            next.truncate(MAX);
        }
        codes.push(code);
        stdout = next;
    }
    Ok(
        json!({"command":command,"stdout":String::from_utf8_lossy(&stdout),"exit_codes":codes,"truncated":truncated}),
    )
}

pub(super) fn sed(input: &str, a: &Value) -> Result<Value> {
    let args = sed::arguments(string(a, "script"), a["quiet"] == true)?;
    let (mut out, code) = execute(
        "sed",
        &args,
        Path::new("."),
        input.as_bytes().to_vec(),
        false,
        Instant::now() + Duration::from_secs(15),
    )?;
    if code != 0 {
        return Err(BAD_SED);
    }
    let truncated = out.len() > 65536;
    out.truncate(65536);
    Ok(json!({"content":String::from_utf8_lossy(&out),"truncated":truncated}))
}
