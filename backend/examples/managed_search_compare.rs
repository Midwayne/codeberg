//! Compare managed search control replies offline without starting a worker.
use codeberg_d::check_control_pair;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io;
use url::Url;

const ADDRESSES: [&str; 2] = ["http://127.0.0.1:40000", "http://127.0.0.1:40001"];
const TOKENS: [&str; 2] = ["synthetic-search-token", "synthetic-update-token"];

#[derive(Deserialize)]
struct Reply {
    enabled: bool,
    code: u16,
    body: String,
}

#[derive(Serialize)]
struct PublicStatus {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args_os().nth(1) {
        Some(flag) if flag == "--handoff" => {
            check_control_pair(io::stdin().lock())?;
            println!("accepted");
            return Ok(());
        }
        Some(_) => return Err("unsupported comparison mode".into()),
        None => {}
    }

    let reply = serde_json::from_reader(io::stdin().lock())?;
    let status = project(reply).unwrap_or_else(|message| PublicStatus {
        status: "error".into(),
        message: Some(message.into()),
    });

    serde_json::to_writer(io::stdout().lock(), &status)?;
    Ok(())
}

fn project(reply: Reply) -> Result<PublicStatus, &'static str> {
    if !(200..300).contains(&reply.code) || reply.body.len() > 64 * 1024 {
        return Err("Web search service unavailable. Restart Codeberg and retry.");
    }

    let body = reply.body.strip_prefix('\u{feff}').unwrap_or(&reply.body);
    let value: Value = serde_json::from_str(body).map_err(|_| INVALID)?;
    let status = value.get("status").and_then(Value::as_str).ok_or(INVALID)?;
    if !matches!(status, "disabled" | "starting" | "ready" | "error") {
        return Err(INVALID);
    }

    let endpoint = field(&value, "url")?;
    let message = field(&value, "message")?;
    if !reply.enabled && status != "disabled" {
        return Err("Web search service did not stop. Retry.");
    }

    if status == "ready" && !endpoint.is_some_and(managed) {
        return Err("Invalid web search service endpoint. Restart Codeberg and retry.");
    }

    if endpoint.is_some_and(private) || message.is_some_and(private) {
        return Err(INVALID);
    }

    Ok(PublicStatus {
        status: status.into(),
        message: message.map(str::to_owned),
    })
}

const INVALID: &str = "Invalid web search service response. Restart Codeberg and retry.";

fn field<'a>(value: &'a Value, key: &str) -> Result<Option<&'a str>, &'static str> {
    value
        .get(key)
        .map(|item| item.as_str().ok_or(INVALID))
        .transpose()
}

fn managed(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };

    url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.username().is_empty()
        && url.password().is_none()
        && !ADDRESSES.contains(&url.origin().ascii_serialization().as_str())
}

fn private(value: &str) -> bool {
    ADDRESSES
        .iter()
        .chain(&TOKENS)
        .any(|marker| value.contains(marker))
}
