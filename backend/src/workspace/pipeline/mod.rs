//! Parse and validate each stage before executing it without a shell.

mod filters;
mod options;
mod parser;
mod process;
mod sed;

use crate::api::{string, Error, Result};
use crate::workspace::Repo;
use process::execute;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(15);
const UNSAFE: Error = Error::new(400, "UNSAFE_PIPE", "pipeline command is not allowed");
const BAD_SED: Error = Error::new(400, "UNSAFE_SED", "sed script uses a disallowed command");
const MAX_SED_BYTES: usize = 64 * 1024;
const MAX: usize = 256 * 1024;

pub(super) fn run(repo: &Repo, request: &Value) -> Result<Value> {
    let command = string(request, "command");
    let deadline = Instant::now() + TIMEOUT;
    let mut stdout = vec![];
    let mut codes = vec![];
    let mut truncated = false;

    for (i, stage) in parser::stages(command)?.into_iter().enumerate() {
        let (cmd, args) = stage.split_first().ok_or(UNSAFE)?;
        let first = i == 0;
        let flags = filters::parse(repo, cmd, args, first)?;
        let (mut next, code) = execute(cmd, &flags, &repo.root, stdout, first, deadline)?;

        if next.len() > MAX {
            truncated = true;
            next.truncate(MAX);
        }

        codes.push(code);
        stdout = next;
    }

    Ok(json!({
        "command": command,
        "stdout": String::from_utf8_lossy(&stdout),
        "exit_codes": codes,
        "truncated": truncated,
    }))
}

pub(super) fn sed(input: &str, request: &Value) -> Result<Value> {
    let args = sed::arguments(string(request, "script"), request["quiet"] == true)?;
    let (mut out, code) = execute(
        "sed",
        &args,
        Path::new("."),
        input.as_bytes().to_vec(),
        false,
        Instant::now() + TIMEOUT,
    )?;

    if code != 0 {
        return Err(BAD_SED);
    }

    let truncated = out.len() > MAX_SED_BYTES;
    out.truncate(MAX_SED_BYTES);

    Ok(json!({
        "content": String::from_utf8_lossy(&out),
        "truncated": truncated,
    }))
}
