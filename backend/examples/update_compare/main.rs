//! Compare a synthetic reply or read status from a disposable test bridge.
mod client;
mod handoff;
mod status;

use serde::Deserialize;
use serde_json::{json, Value};
use std::io;

const MAX_BODY: usize = 64 * 1024;
const FIXTURE_VALUES: [&str; 2] = ["synthetic-control-marker", "http://127.0.0.1:1"];

#[derive(Deserialize)]
struct Reply {
    code: u16,
    body: String,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args_os().nth(1);
    let response = match mode.as_deref() {
        None => {
            let reply = serde_json::from_reader(io::stdin().lock())?;
            project(reply, &FIXTURE_VALUES)
        }
        Some(flag) if flag == "--handoff" => {
            handoff::read(io::stdin().lock())?;
            println!("accepted");
            return Ok(());
        }
        Some(flag) if flag == "--status" => {
            let bridge = handoff::read(io::stdin().lock())?;
            client::status(bridge).await
        }
        _ => return Err("unsupported comparison mode".into()),
    };

    serde_json::to_writer(io::stdout().lock(), &response)?;
    Ok(())
}

fn project(reply: Reply, private: &[&str]) -> Value {
    if reply.body.len() > MAX_BODY {
        return unavailable();
    }

    // Match the browser server's UTF-8 decoder on a leading byte-order mark.
    let body = reply.body.strip_prefix('\u{feff}').unwrap_or(&reply.body);

    match reply.code {
        409 => error(409, status::refusal(body, private)),
        200..=299 => match status::public(body, private) {
            Some(body) => json!({"status": 200, "body": body}),
            None => error(
                503,
                "Invalid update service response. Restart Codeberg and retry.",
            ),
        },
        _ => unavailable(),
    }
}

fn unavailable() -> Value {
    error(
        503,
        "Update service unavailable. Restart Codeberg and retry.",
    )
}

fn error(status: u16, message: &str) -> Value {
    json!({"status": status, "body": {"error": message}})
}
