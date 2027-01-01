//! Compare synthetic replies or read from a disposable managed search bridge.
#[cfg(unix)]
mod cycle;
#[cfg(unix)]
mod owner;

use codeberg_d::managed_search::{project, Operation, SearchBridge};
use codeberg_d::tool_settings::{agent_environment, propose, ChangeError, Preferences};
use codeberg_d::ControlReply;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io;

const PRIVATE: [&str; 4] = [
    "http://127.0.0.1:40000",
    "http://127.0.0.1:40001",
    "synthetic-search-token",
    "synthetic-update-token",
];

#[derive(Deserialize)]
struct Fixture {
    enabled: bool,
    #[serde(flatten)]
    reply: ControlReply,
}

#[derive(Deserialize)]
struct ToolsFixture {
    stored: Option<String>,
    managed: bool,
    reply: ControlReply,
}

fn tools(input: ToolsFixture) -> Value {
    let prefs = match Preferences::resolve(input.stored.as_deref()) {
        Ok(prefs) => prefs,
        Err(message) => return json!({"status":503,"body":{"error":message}}),
    };

    let worker = input
        .managed
        .then(|| project(input.reply, prefs.use_managed(), &PRIVATE));

    json!({"status":200,"body":prefs.snapshot(worker)})
}

#[derive(Deserialize)]
struct ChangeFixture {
    stored: Option<String>,
    change: Value,
    reply: Option<ControlReply>,
}

fn rejected(reason: ChangeError) -> Value {
    match reason {
        ChangeError::BadRequest(error) => json!({"status":400,"body":{"error":error}}),
        ChangeError::InvalidFile(error) => json!({"status":503,"body":{"error":error}}),
    }
}

fn change(input: ChangeFixture) -> serde_json::Result<Value> {
    let proposal = match propose(input.stored.as_deref(), &input.change) {
        Ok(proposal) => proposal,
        Err(reason) => return Ok(rejected(reason)),
    };

    let mut result = json!({
        "status": 200,
        "next": proposal.next,
        "document": proposal.document()?,
    });

    let worker = input.reply.map(|reply| {
        let enabled = proposal.preferences.use_managed();
        result["configure"] = json!(enabled);
        project(reply, enabled, &PRIVATE)
    });

    result["body"] = proposal.preferences.snapshot(worker);
    Ok(result)
}

#[derive(Deserialize)]
struct AgentFixture {
    #[serde(flatten)]
    tools: ToolsFixture,
    path: String,
    expected: Value,
    calls: Value,
}

fn matches_environment(input: AgentFixture) -> bool {
    let fixture = input.tools;
    let prefs = Preferences::resolve(fixture.stored.as_deref()).ok();
    let mut calls = json!([]);
    let worker = prefs.as_ref().filter(|_| fixture.managed).map(|prefs| {
        let enabled = prefs.use_managed();
        calls = json!([["PUT", enabled]]);
        project(fixture.reply, enabled, &PRIVATE)
    });

    let values = agent_environment(&input.path, prefs.as_ref(), worker.as_ref());

    input.expected == json!(values) && input.calls == calls
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let status = match std::env::args_os().nth(1) {
        Some(flag) if flag == "--handoff" => {
            SearchBridge::read(io::stdin().lock())?;
            println!("accepted");
            return Ok(());
        }
        Some(flag) if flag == "--status" || flag == "--enable" || flag == "--disable" => {
            let operation = if flag == "--status" {
                Operation::Inspect(true)
            } else {
                Operation::Configure(flag == "--enable")
            };
            let bridge = SearchBridge::read(io::stdin().lock())?;

            bridge.request(operation).await
        }
        Some(flag) if flag == "--tools" => {
            let input = serde_json::from_reader(io::stdin().lock())?;
            serde_json::to_writer(io::stdout().lock(), &tools(input))?;
            return Ok(());
        }
        Some(flag) if flag == "--change" => {
            let input = serde_json::from_reader(io::stdin().lock())?;
            serde_json::to_writer(io::stdout().lock(), &change(input)?)?;
            return Ok(());
        }
        #[cfg(unix)]
        Some(flag) if flag == "--owner" => {
            let input = serde_json::from_reader(io::stdin().lock())?;
            let result = owner::run(input).await?;
            serde_json::to_writer(io::stdout().lock(), &result)?;
            return Ok(());
        }
        #[cfg(unix)]
        Some(flag) if flag == "--restore" => {
            let input = serde_json::from_reader(io::stdin().lock())?;
            let result = owner::restore(input).await?;
            serde_json::to_writer(io::stdout().lock(), &result)?;
            return Ok(());
        }
        #[cfg(unix)]
        Some(flag) if flag == "--cycle" => return cycle::run().await,
        Some(flag) if flag == "--environment" => {
            let input = serde_json::from_reader(io::stdin().lock())?;
            if !matches_environment(input) {
                return Err("environment mismatch".into());
            }
            println!("matched");
            return Ok(());
        }
        Some(_) => return Err("unsupported comparison mode".into()),
        None => {
            let input: Fixture = serde_json::from_reader(io::stdin().lock())?;
            project(input.reply, input.enabled, &PRIVATE)
        }
    };

    serde_json::to_writer(io::stdout().lock(), &status)?;
    Ok(())
}
