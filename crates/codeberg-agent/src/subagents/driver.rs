//! Extensible subagent step-driver trait and default `LlmProvider`-backed driver.

use std::sync::Arc;

use async_trait::async_trait;
use codeberg_llm::{LlmProvider, Message, ModelRequest, ModelTarget, ReasoningEffort, SystemBlock};
use futures::future::join_all;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::tools::core::{ToolCallContext, ToolOutcome, ToolRegistry};
use crate::tools::mcp_bridge::LOAD_MCP_TOOLS;

use super::config::SubagentError;
use super::driver_helpers::{
    accumulate_usage, active_tool_definitions, all_calls_read_only,
    collect_active_mcp_from_history, collect_text, collect_tool_calls, outcome_to_tool_content,
    record_loaded_mcp_names,
};
use super::progress::SubagentProgressHandle;
use super::prompt::FINAL_REPORT_REQUEST;
use super::report::SubagentUsage;

/// Inputs supplied to one invocation of a `StepDriver`.
pub struct DriverRequest {
    pub system_prompt: String,
    pub messages: Vec<Message>,
    pub tools: ToolRegistry,
    pub max_steps: Option<usize>,
    pub tool_ctx: ToolCallContext,
}

/// Result produced by a completed `StepDriver` invocation.
#[derive(Debug, Clone)]
pub struct DriverOutput {
    pub response_messages: Vec<Message>,
    pub text: String,
    pub steps: usize,
    pub tool_calls: usize,
    pub usage: SubagentUsage,
    pub hit_step_limit: bool,
}

/// Execution strategy backing a subagent turn.
///
/// Decouples subagent orchestration from the step loop so turns can run on the
/// built-in `LlmSubagentDriver` standalone or later wrap the full `AgentLoop`.
#[async_trait]
pub trait StepDriver: Send + Sync {
    /// Executes the conversation in `req` until completion, step cap, error, or cancellation.
    async fn run(
        &self,
        req: DriverRequest,
        progress: &SubagentProgressHandle,
        cancel: CancellationToken,
    ) -> Result<DriverOutput, SubagentError>;
}

/// Default `StepDriver` running a bounded tool-calling loop over `Arc<dyn LlmProvider>`.
pub struct LlmSubagentDriver {
    provider: Arc<dyn LlmProvider>,
    target: ModelTarget,
    reasoning_effort: Option<ReasoningEffort>,
    max_tokens: Option<u32>,
}

impl LlmSubagentDriver {
    /// Creates a driver backed by `provider` targeting `target`.
    pub fn new(provider: Arc<dyn LlmProvider>, target: ModelTarget) -> Self {
        Self {
            provider,
            target,
            reasoning_effort: None,
            max_tokens: None,
        }
    }

    /// Overrides the reasoning effort sent on each step request.
    pub fn with_reasoning_effort(mut self, effort: Option<ReasoningEffort>) -> Self {
        self.reasoning_effort = effort;
        self
    }

    /// Overrides the maximum output tokens requested per step.
    pub fn with_max_tokens(mut self, max_tokens: Option<u32>) -> Self {
        self.max_tokens = max_tokens;
        self
    }
}

#[async_trait]
impl StepDriver for LlmSubagentDriver {
    async fn run(
        &self,
        req: DriverRequest,
        progress: &SubagentProgressHandle,
        cancel: CancellationToken,
    ) -> Result<DriverOutput, SubagentError> {
        let mut history = req.messages;
        let mut response_messages: Vec<Message> = Vec::new();
        let mut total_usage = SubagentUsage::default();
        let mut total_tool_calls = 0usize;
        let mut step_index = 0usize;
        let mut active_mcp = collect_active_mcp_from_history(&history);

        loop {
            if cancel.is_cancelled() {
                return Err(SubagentError::Cancelled);
            }

            let step_number = step_index + 1;
            progress.step(step_number);

            let is_final_forced = req
                .max_steps
                .is_some_and(|cap| cap >= 2 && step_number >= cap);

            if is_final_forced {
                let prompt = Message::user_text(FINAL_REPORT_REQUEST);
                history.push(prompt.clone());
                response_messages.push(prompt);
            }

            let tool_defs = if is_final_forced {
                Vec::new()
            } else {
                active_tool_definitions(&req.tools, &active_mcp)
            };

            let model_req = ModelRequest {
                target: self.target.clone(),
                system: vec![SystemBlock::new(req.system_prompt.clone())],
                messages: history.clone(),
                tools: tool_defs,
                reasoning_effort: self.reasoning_effort,
                max_tokens: self.max_tokens,
                temperature: None,
                response_format: None,
                cache_control: None,
                prompt_cache_key: None,
            };

            let response = self
                .provider
                .generate(model_req, cancel.clone())
                .await
                .map_err(|err| {
                    if matches!(err, codeberg_llm::LlmError::Cancelled) || cancel.is_cancelled() {
                        SubagentError::Cancelled
                    } else {
                        SubagentError::Driver(format!("{}: {err}", err.code()))
                    }
                })?;

            if let Some(usage) = response.usage {
                accumulate_usage(&mut total_usage, &usage);
            }

            let assistant_msg = Message::assistant(response.content.clone());
            history.push(assistant_msg.clone());
            response_messages.push(assistant_msg);

            let text = collect_text(&response.content);
            let tool_calls = collect_tool_calls(&response.content);
            let hit_cap = req.max_steps.is_some_and(|cap| step_number >= cap);

            if is_final_forced || tool_calls.is_empty() || hit_cap {
                return Ok(DriverOutput {
                    response_messages,
                    text,
                    steps: step_number,
                    tool_calls: total_tool_calls,
                    usage: total_usage,
                    hit_step_limit: hit_cap,
                });
            }

            let executed = execute_tool_batch(
                &req.tools,
                &req.tool_ctx,
                tool_calls,
                progress,
                &cancel,
                &mut total_tool_calls,
            )
            .await?;

            for (call_id, name, outcome) in executed {
                if name == LOAD_MCP_TOOLS {
                    if let ToolOutcome::Ok { ref output, .. } = outcome {
                        record_loaded_mcp_names(output, &mut active_mcp);
                    }
                }

                let (content, is_error) = outcome_to_tool_content(outcome);
                let tool_msg = Message::tool_result(call_id, Some(name), content, is_error);
                history.push(tool_msg.clone());
                response_messages.push(tool_msg);
            }

            step_index += 1;
        }
    }
}

async fn execute_tool_batch(
    tools: &ToolRegistry,
    base_ctx: &ToolCallContext,
    tool_calls: Vec<(String, String, Value)>,
    progress: &SubagentProgressHandle,
    cancel: &CancellationToken,
    total_tool_calls: &mut usize,
) -> Result<Vec<(String, String, ToolOutcome)>, SubagentError> {
    if all_calls_read_only(tools, &tool_calls) {
        if cancel.is_cancelled() {
            return Err(SubagentError::Cancelled);
        }

        let futs = tool_calls.into_iter().map(|(call_id, name, arguments)| {
            *total_tool_calls += 1;
            progress.tool(&name, &arguments);

            let child_ctx = build_child_ctx(base_ctx, &call_id, cancel);

            async move {
                let outcome = tools.execute(&name, arguments, &child_ctx).await;
                (call_id, name, outcome)
            }
        });

        let outcomes = join_all(futs).await;

        if cancel.is_cancelled() {
            return Err(SubagentError::Cancelled);
        }

        return Ok(outcomes);
    }

    let mut outcomes = Vec::with_capacity(tool_calls.len());

    for (call_id, name, arguments) in tool_calls {
        if cancel.is_cancelled() {
            return Err(SubagentError::Cancelled);
        }

        *total_tool_calls += 1;
        progress.tool(&name, &arguments);

        let child_ctx = build_child_ctx(base_ctx, &call_id, cancel);
        let outcome = tools.execute(&name, arguments, &child_ctx).await;
        outcomes.push((call_id, name, outcome));
    }

    Ok(outcomes)
}

fn build_child_ctx(
    base_ctx: &ToolCallContext,
    call_id: &str,
    cancel: &CancellationToken,
) -> ToolCallContext {
    ToolCallContext {
        tool_call_id: call_id.to_owned(),
        project_id: base_ctx.project_id.clone(),
        chat_id: base_ctx.chat_id.clone(),
        run_id: base_ctx.run_id.clone(),
        cancel: cancel.clone(),
        progress_tx: None,
        context_store: base_ctx.context_store.clone(),
    }
}
