//! Newline-delimited JSON-RPC request parsing, reply encoding, and tool dispatch.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use codeberg_mcp::is_deferred_mcp_tool;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::config::MAX_SCRIPT_CALLS_IN_FLIGHT;
use super::mcp::mcp_error_text;
use crate::tools::core::{ToolCallContext, ToolOutcome, ToolRegistry};

/// One JSON-RPC line emitted by the Python prelude on stdout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptRequest {
    pub id: i64,
    pub tool: String,
    #[serde(default)]
    pub args: Value,
}

/// One JSON-RPC reply sent back to the Python prelude on stdin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ScriptReply {
    Ok { id: i64, ok: bool, result: Value },
    Err { id: i64, ok: bool, error: String },
}

impl ScriptReply {
    /// Builds a successful reply carrying `result`.
    pub fn ok(id: i64, result: Value) -> Self {
        Self::Ok {
            id,
            ok: true,
            result,
        }
    }

    /// Builds an error reply surfaced as `ToolError` in Python.
    pub fn err(id: i64, error: impl Into<String>) -> Self {
        Self::Err {
            id,
            ok: false,
            error: error.into(),
        }
    }

    /// Returns the numeric request identifier this reply answers.
    pub fn id(&self) -> i64 {
        match self {
            Self::Ok { id, .. } | Self::Err { id, .. } => *id,
        }
    }
}

/// Parses a stdout line as a [`ScriptRequest`], returning `None` for non-protocol output.
pub fn parse_request(line: &str) -> Option<ScriptRequest> {
    if !line.starts_with('{') {
        return None;
    }

    let value: Value = serde_json::from_str(line).ok()?;
    let id = value.get("id").and_then(Value::as_i64)?;
    let tool = value.get("tool").and_then(Value::as_str)?.to_string();
    let args = match value.get("args") {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        _ => json!({}),
    };

    Some(ScriptRequest { id, tool, args })
}

/// Serializes a reply as one JSON line, turning serialization errors into error replies.
pub fn encode_reply(reply: &ScriptReply) -> String {
    match serde_json::to_string(reply) {
        Ok(encoded) => format!("{encoded}\n"),
        Err(err) => {
            let fallback = ScriptReply::err(reply.id(), format!("result is not JSON: {err}"));
            let encoded = serde_json::to_string(&fallback).unwrap_or_else(|_| {
                "{\"id\":0,\"ok\":false,\"error\":\"result is not JSON\"}\n".to_string()
            });
            format!("{encoded}\n")
        }
    }
}

/// Dispatches script tool requests against allowed tools with bounded concurrency.
pub struct ScriptDispatcher {
    registry: ToolRegistry,
    allowed: BTreeSet<String>,
    parent_ctx: ToolCallContext,
    cancel: CancellationToken,
    gate: Arc<Semaphore>,
    calls: AtomicUsize,
}

impl ScriptDispatcher {
    /// Creates a dispatcher limited to `allowed` tool names with a child cancellation token.
    pub fn new(
        registry: ToolRegistry,
        allowed: BTreeSet<String>,
        parent_ctx: ToolCallContext,
    ) -> Self {
        let cancel = parent_ctx.cancel.child_token();

        Self {
            registry,
            allowed,
            parent_ctx,
            cancel,
            gate: Arc::new(Semaphore::new(MAX_SCRIPT_CALLS_IN_FLIGHT)),
            calls: AtomicUsize::new(0),
        }
    }

    /// Cancels all in-flight RPC tool calls initiated by this script run.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    /// Returns total allowed tool invocations dispatched by this script run.
    pub fn call_count(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }

    /// Executes one tool request, returning an error reply if disallowed or failing.
    pub async fn dispatch(&self, request: ScriptRequest) -> ScriptReply {
        if self.cancel.is_cancelled() {
            return ScriptReply::err(request.id, "script execution cancelled");
        }

        if !self.allowed.contains(&request.tool) {
            return ScriptReply::err(request.id, unavailable_message(&request.tool));
        }

        let _permit = tokio::select! {
            biased;
            () = self.cancel.cancelled() => {
                return ScriptReply::err(request.id, "script execution cancelled");
            }
            permit = self.gate.acquire() => match permit {
                Ok(permit) => permit,
                Err(_) => return ScriptReply::err(request.id, "script dispatcher closed"),
            },
        };

        if self.cancel.is_cancelled() {
            return ScriptReply::err(request.id, "script execution cancelled");
        }

        let seq = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
        let mut call_ctx = self.parent_ctx.clone();
        call_ctx.tool_call_id = format!("{}:script:{seq}", self.parent_ctx.tool_call_id);
        call_ctx.cancel = self.cancel.clone();

        match self
            .registry
            .execute(&request.tool, request.args, &call_ctx)
            .await
        {
            ToolOutcome::Ok { output, .. } => reply_for_output(request.id, output),
            ToolOutcome::Error { message, .. } => ScriptReply::err(request.id, message),
        }
    }
}

fn reply_for_output(id: i64, output: Value) -> ScriptReply {
    if let Some(error) = single_error_field(&output) {
        return ScriptReply::err(id, error);
    }

    if let Some(error) = mcp_error_text(&output) {
        return ScriptReply::err(id, error);
    }

    ScriptReply::ok(id, output)
}

fn single_error_field(value: &Value) -> Option<String> {
    let obj = value.as_object()?;

    if obj.len() != 1 {
        return None;
    }

    obj.get("error")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn unavailable_message(name: &str) -> String {
    if !is_deferred_mcp_tool(name) {
        return format!("unknown or unavailable tool: {name}");
    }

    format!(
        "MCP tool not callable from scripts: {name}. Load it with load_mcp_tools first; \
         a tool its server does not mark read-only also needs that server in CODEBERG_SCRIPT_MCP."
    )
}
