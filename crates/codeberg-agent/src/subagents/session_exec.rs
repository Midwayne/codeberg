//! Single-session subagent execution with drop-safe rollback and transcript persistence.

use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use codeberg_llm::Message;

use crate::tools::core::ToolCallContext;

use super::config::SubagentError;
use super::driver::DriverRequest;
use super::interrupted::INTERRUPTED_REPORT_ERROR;
use super::progress::SubagentProgressHandle;
use super::prompt::{subagent_system_prompt, OfferedTools};
use super::report::{SubagentReport, SubagentStatus};
use super::roles::derive_role_tools;
use super::runner::SubagentRuntime;
use super::store::{SubagentSession, SubagentStore};
use super::transcript::save_transcript;

struct BusyGuard {
    store: Arc<SubagentStore>,
    session_id: String,
    history_len: usize,
    armed: bool,
}

impl BusyGuard {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        if self.armed {
            rollback_turn(&self.store, &self.session_id, self.history_len);
        }
    }
}

/// Sends `input` to `session_id`, enforces depth/concurrency bounds, and persists its transcript.
pub async fn send_to_session(
    runtime: &SubagentRuntime,
    store: &Arc<SubagentStore>,
    session_id: &str,
    input: String,
    ctx: &ToolCallContext,
    progress: &SubagentProgressHandle,
) -> Result<SubagentReport, SubagentError> {
    if !runtime.config.enabled {
        return Err(SubagentError::Disabled);
    }

    let next_depth = runtime.current_depth + 1;

    if next_depth > runtime.config.max_depth {
        return Err(SubagentError::DepthExceeded {
            current: next_depth,
            max_depth: runtime.config.max_depth,
        });
    }

    let (base_meta, history_len, messages_snapshot) = begin_turn(store, session_id, &input)?;
    let mut guard = BusyGuard {
        store: Arc::clone(store),
        session_id: session_id.to_owned(),
        history_len,
        armed: true,
    };

    let chat_scope = runtime.scopes.for_chat(ctx.chat_id.as_deref());
    let permit = tokio::select! {
        biased;
        () = ctx.cancel.cancelled() => {
            return Err(SubagentError::Cancelled);
        }
        acquired = chat_scope.gate.acquire_owned() => {
            acquired.map_err(|_| SubagentError::Cancelled)?
        }
    };

    let started = Instant::now();
    progress.start(epoch_ms());

    let scoped_tools = derive_role_tools(
        &base_meta.role,
        &runtime.role_catalog,
        &runtime.base_tools,
        next_depth,
        runtime.config.max_depth,
    );

    let offered = OfferedTools {
        loads_mcp: scoped_tools.get("load_mcp_tools").is_some(),
        worklist: scoped_tools.get("worklist_add").is_some(),
    };

    let driver_req = DriverRequest {
        system_prompt: subagent_system_prompt(&base_meta.role, &runtime.role_catalog, offered),
        messages: messages_snapshot,
        tools: scoped_tools,
        max_steps: runtime.config.max_steps,
        tool_ctx: ctx.clone(),
    };

    let outcome = runtime
        .driver
        .run(driver_req, progress, ctx.cancel.clone())
        .await;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    drop(permit);

    match outcome {
        Ok(output) => {
            guard.disarm();
            let updated = commit_turn(store, session_id, &output.response_messages);
            let status = if output.hit_step_limit {
                SubagentStatus::Incomplete
            } else {
                SubagentStatus::Completed
            };

            let transcript = match (&ctx.context_store, updated.as_ref()) {
                (Some(cs), Some(sess)) => {
                    save_transcript(cs, sess, ctx.chat_id.as_deref(), Some(status), None)
                        .await
                        .ok()
                        .map(|p| p.display().to_string())
                }
                _ => None,
            };

            let report_text = truncate_report(
                output.text.trim(),
                runtime.config.max_report_chars,
                transcript.as_deref(),
            );

            Ok(SubagentReport {
                agent_id: base_meta.id,
                description: base_meta.description,
                agent_type: base_meta.role,
                status,
                report: Some(report_text),
                report_truncated: None,
                error: None,
                tool_calls: output.tool_calls,
                steps: Some(output.steps),
                activity: None,
                started_at: None,
                elapsed_ms: Some(elapsed_ms),
                usage: Some(output.usage),
                transcript,
            })
        }
        Err(SubagentError::Cancelled) => {
            guard.disarm();
            let rolled = rollback_turn(store, session_id, history_len);
            save_interrupted_transcript(ctx, rolled.as_ref()).await;
            Err(SubagentError::Cancelled)
        }
        Err(err) => {
            guard.disarm();
            rollback_turn(store, session_id, history_len);
            Ok(failed_report(base_meta, err.to_string(), elapsed_ms))
        }
    }
}

pub(crate) async fn save_interrupted_transcript(
    ctx: &ToolCallContext,
    session: Option<&SubagentSession>,
) {
    if let (Some(cs), Some(sess)) = (&ctx.context_store, session) {
        let _ = save_transcript(
            cs,
            sess,
            ctx.chat_id.as_deref(),
            Some(SubagentStatus::Failed),
            Some(INTERRUPTED_REPORT_ERROR.to_owned()),
        )
        .await;
    }
}

fn begin_turn(
    store: &SubagentStore,
    session_id: &str,
    input: &str,
) -> Result<(SubagentSession, usize, Vec<Message>), SubagentError> {
    store
        .update(session_id, |session| {
            if session.busy {
                return Err(SubagentError::Busy(session.id.clone()));
            }

            let history_len = session.messages.len();
            session.busy = true;
            session.messages.push(Message::user_text(input));

            Ok((session.clone(), history_len, session.messages.clone()))
        })
        .ok_or_else(|| SubagentError::UnknownSubagent(session_id.to_owned()))?
}

fn commit_turn(
    store: &SubagentStore,
    session_id: &str,
    response_messages: &[Message],
) -> Option<SubagentSession> {
    store.update(session_id, |session| {
        session.messages.extend_from_slice(response_messages);
        session.busy = false;
        session.clone()
    })
}

fn rollback_turn(
    store: &SubagentStore,
    session_id: &str,
    history_len: usize,
) -> Option<SubagentSession> {
    store.update(session_id, |session| {
        session.messages.truncate(history_len);
        session.busy = false;
        session.clone()
    })
}

fn failed_report(meta: SubagentSession, error: String, elapsed_ms: u64) -> SubagentReport {
    SubagentReport {
        agent_id: meta.id,
        description: meta.description,
        agent_type: meta.role,
        status: SubagentStatus::Failed,
        report: None,
        report_truncated: None,
        error: Some(error),
        tool_calls: 0,
        steps: None,
        activity: None,
        started_at: None,
        elapsed_ms: Some(elapsed_ms),
        usage: None,
        transcript: None,
    }
}

fn truncate_report(report: &str, max_chars: usize, transcript: Option<&str>) -> String {
    if report.chars().count() <= max_chars {
        return report.to_owned();
    }

    let head: String = report.chars().take(max_chars).collect();
    let rest = match transcript {
        Some(path) => format!("the full text is in {path}"),
        None => "the transcript could not be saved".to_owned(),
    };

    format!("{head}\n… (report truncated; {rest})")
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
