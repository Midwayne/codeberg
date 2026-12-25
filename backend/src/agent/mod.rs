//! Private agent IPC. No HTTP client can select a chat database or filesystem root.
mod context;
mod sessions;

use crate::Result;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

pub(super) fn run() -> Result<()> {
    let mut database = None;
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?)?;
        let result = if request["op"] == "context" {
            context::scan(&request)
        } else {
            sessions::handle(&mut database, &request)
        };
        let response = match result {
            Ok(value) => json!({"value":value}),
            Err(err) => json!({"error":err.to_string()}),
        };
        serde_json::to_writer(&mut stdout, &response)?;
        writeln!(stdout)?;
        stdout.flush()?;
    }
    Ok(())
}
