//! Private read-only update control. The launcher supplies the port and token once.
mod client;
mod status;

use crate::control_input;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;

const MAX_BODY: usize = 64 * 1024;

pub struct UpdateBridge(control_input::Handoff);

impl UpdateBridge {
    pub fn read(input: impl Read) -> Result<Self, &'static str> {
        control_input::read(input).map(Self)
    }

    pub async fn status(&self) -> BrowserStatus {
        client::status(&self.0).await
    }
}

#[derive(Serialize)]
pub struct BrowserStatus {
    pub status: u16,
    pub body: Value,
}

#[derive(Deserialize)]
pub struct Reply {
    code: u16,
    body: String,
}

pub fn project(reply: Reply, private: &[&str]) -> BrowserStatus {
    if reply.body.len() > MAX_BODY {
        return unavailable();
    }

    // Match the browser server's UTF-8 decoder on a leading byte-order mark.
    let body = reply.body.strip_prefix('\u{feff}').unwrap_or(&reply.body);

    match reply.code {
        409 => error(409, status::refusal(body, private)),
        200..=299 => match status::public(body, private) {
            Some(body) => BrowserStatus { status: 200, body },
            None => error(
                503,
                "Invalid update service response. Restart Codeberg and retry.",
            ),
        },
        _ => unavailable(),
    }
}

fn unavailable() -> BrowserStatus {
    error(
        503,
        "Update service unavailable. Restart Codeberg and retry.",
    )
}

fn error(status: u16, message: &str) -> BrowserStatus {
    BrowserStatus {
        status,
        body: json!({"error": message}),
    }
}
