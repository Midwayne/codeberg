//! Private update control. The launcher supplies the port and token once.
mod status;

pub use crate::control_client::Reply;
use crate::control_client::MAX_BODY;
use crate::control_input::{self, ControlPair, Handoff};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::Arc;

enum Credentials {
    Standalone(Handoff),
    Paired(Arc<ControlPair>),
}

pub struct UpdateBridge(Credentials);

impl UpdateBridge {
    pub fn read(input: impl Read) -> Result<Self, &'static str> {
        control_input::read(input).map(|handoff| Self(Credentials::Standalone(handoff)))
    }

    pub(crate) fn paired(pair: Arc<ControlPair>) -> Self {
        Self(Credentials::Paired(pair))
    }

    fn endpoint(&self) -> &Handoff {
        match &self.0 {
            Credentials::Standalone(handoff) => handoff,
            Credentials::Paired(pair) => &pair.update,
        }
    }

    pub async fn status(&self) -> BrowserStatus {
        self.response(self.endpoint().status().await)
    }

    pub async fn check(&self) -> BrowserStatus {
        self.response(self.endpoint().check_update().await)
    }

    pub async fn restart(&self, version: Option<&str>) -> BrowserStatus {
        let mut response = self.response(self.endpoint().restart_update(version).await);
        if response.status == 200 {
            response.status = 202;
        }

        response
    }

    fn response(&self, reply: Option<Reply>) -> BrowserStatus {
        let Some(reply) = reply else {
            return unavailable();
        };

        match &self.0 {
            Credentials::Standalone(handoff) => {
                project(reply, &[&handoff.origin(), &handoff.token])
            }
            Credentials::Paired(pair) => {
                pair.with_private_values(|private| project(reply, private))
            }
        }
    }
}

#[derive(Serialize)]
pub struct BrowserStatus {
    pub status: u16,
    pub body: Value,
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
