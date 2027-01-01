//! Inspect or configure the paired managed worker without exposing its endpoint.
use crate::control_client::{Reply, MAX_BODY};
use crate::control_input::{self, ControlPair};
use crate::update_bridge::UpdateBridge;
use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::sync::Arc;
use url::Url;

const UNAVAILABLE: &str = "Web search service unavailable. Restart Codeberg and retry.";

pub enum Operation {
    Inspect(bool),
    Configure(bool),
}

pub struct SearchBridge(Arc<ControlPair>);

impl SearchBridge {
    pub fn read(input: impl Read) -> Result<Self, &'static str> {
        control_input::read_pair(input).map(|pair| Self(Arc::new(pair)))
    }

    pub fn updates(&self) -> UpdateBridge {
        UpdateBridge::paired(self.0.clone())
    }

    pub async fn request(&self, operation: Operation) -> PublicStatus {
        let (enabled, reply) = match operation {
            Operation::Inspect(enabled) => (enabled, self.0.search.status().await),
            Operation::Configure(enabled) => (enabled, self.0.configure_search(enabled).await),
        };
        let Some(reply) = reply else {
            return error(UNAVAILABLE);
        };

        self.0
            .with_private_values(|private| project(reply, enabled, private))
    }
}

#[derive(Serialize)]
pub struct PublicStatus {
    pub(crate) status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) message: Option<String>,
    #[serde(skip)]
    pub(crate) worker_url: Option<String>,
}

pub fn project(reply: Reply, enabled: bool, private: &[&str]) -> PublicStatus {
    validate(reply, enabled, private).unwrap_or_else(error)
}

fn error(message: &str) -> PublicStatus {
    PublicStatus {
        status: "error".into(),
        message: Some(message.into()),
        worker_url: None,
    }
}

fn validate(reply: Reply, enabled: bool, private: &[&str]) -> Result<PublicStatus, &'static str> {
    if !(200..300).contains(&reply.code) || reply.body.len() > MAX_BODY {
        return Err(UNAVAILABLE);
    }

    let body = reply.body.strip_prefix('\u{feff}').unwrap_or(&reply.body);
    let value: Value = serde_json::from_str(body).map_err(|_| INVALID)?;
    let status = value.get("status").and_then(Value::as_str).ok_or(INVALID)?;
    if !matches!(status, "disabled" | "starting" | "ready" | "error") {
        return Err(INVALID);
    }

    let endpoint = field(&value, "url")?;
    let message = field(&value, "message")?;
    if !enabled && status != "disabled" {
        return Err("Web search service did not stop. Retry.");
    }

    if status == "ready" && !endpoint.is_some_and(|value| managed(value, private)) {
        return Err("Invalid web search service endpoint. Restart Codeberg and retry.");
    }

    let sensitive = |value: &str| private.iter().any(|marker| value.contains(marker));
    if endpoint.is_some_and(sensitive) || message.is_some_and(sensitive) {
        return Err(INVALID);
    }

    Ok(PublicStatus {
        status: status.into(),
        message: message.map(str::to_owned),
        worker_url: endpoint.filter(|_| status == "ready").map(str::to_owned),
    })
}

const INVALID: &str = "Invalid web search service response. Restart Codeberg and retry.";

fn field<'a>(value: &'a Value, key: &str) -> Result<Option<&'a str>, &'static str> {
    value
        .get(key)
        .map(|item| item.as_str().ok_or(INVALID))
        .transpose()
}

fn managed(value: &str, private: &[&str]) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };

    url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.username().is_empty()
        && url.password().is_none()
        && !private.contains(&url.origin().ascii_serialization().as_str())
}
