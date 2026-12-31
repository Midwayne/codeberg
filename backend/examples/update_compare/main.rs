//! Offline only. Read a synthetic bridge reply from stdin without contacting a launcher.
mod handoff;
mod status;

use serde::Deserialize;
use serde_json::{json, Value};
use std::io;

const FIXTURE_VALUES: [&str; 2] = ["synthetic-control-marker", "http://127.0.0.1:1"];

#[derive(Deserialize)]
struct Reply {
    code: u16,
    body: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--handoff")) {
        handoff::verify(io::stdin().lock())?;
        println!("accepted");
        return Ok(());
    }

    let reply: Reply = serde_json::from_reader(io::stdin().lock())?;
    let response = project(reply, &FIXTURE_VALUES);
    serde_json::to_writer(io::stdout().lock(), &response)?;

    Ok(())
}

fn project(reply: Reply, private: &[&str]) -> Value {
    match reply.code {
        409 => error(409, status::refusal(&reply.body, private)),
        200..=299 => match status::public(&reply.body, private) {
            Some(body) => json!({"status": 200, "body": body}),
            None => error(
                503,
                "Invalid update service response. Restart Codeberg and retry.",
            ),
        },
        _ => error(
            503,
            "Update service unavailable. Restart Codeberg and retry.",
        ),
    }
}

fn error(status: u16, message: &str) -> Value {
    json!({"status": status, "body": {"error": message}})
}
