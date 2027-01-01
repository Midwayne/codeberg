//! Extensible subagent step-driver trait and default `LlmProvider`-backed driver.

use std::sync::Arc;

use async_trait::async_trait;
use codeberg_llm::{
    ContentBlock, LlmProvider, Message, ModelRequest, ModelTarget, ReasoningEffort, SystemBlock,
    TokenUsage,
};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::tools::core::{ToolCallContext, ToolOutcome, ToolRegistry};

use super::config::SubagentError;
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
        let tool_defs = req.tools.llm_definitions();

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

            let model_req = ModelRequest {
                target: self.target.clone(),
                system: vec![SystemBlock::new(req.system_prompt.clone())],
                messages: history.clone(),
                tools: if is_final_forced {
                    Vec::new()
                } else {
                    tool_defs.clone()
                },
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

            for (call_id, name, arguments) in tool_calls {
                if cancel.is_cancelled() {
                    return Err(SubagentError::Cancelled);
                }

                total_tool_calls += 1;
                progress.tool(&name, &arguments);

                let child_ctx = ToolCallContext {
                    tool_call_id: call_id.clone(),
                    project_id: req.tool_ctx.project_id.clone(),
                    chat_id: req.tool_ctx.chat_id.clone(),
                    run_id: req.tool_ctx.run_id.clone(),
                    cancel: cancel.clone(),
                    progress_tx: None,
                    context_store: req.tool_ctx.context_store.clone(),
                };

                let outcome = req.tools.execute(&name, arguments, &child_ctx).await;
                let (content, is_error) = outcome_to_tool_content(outcome);
                let tool_msg = Message::tool_result(call_id, Some(name), content, is_error);
                history.push(tool_msg.clone());
                response_messages.push(tool_msg);
            }

            step_index += 1;
        }
    }
}

fn accumulate_usage(total: &mut SubagentUsage, usage: &TokenUsage) {
    total.input_tokens = total.input_tokens.saturating_add(usage.input_tokens);
    total.output_tokens = total.output_tokens.saturating_add(usage.output_tokens);
}

fn collect_text(content: &[ContentBlock]) -> String {
    content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            ContentBlock::Image { .. }
            | ContentBlock::Reasoning { .. }
            | ContentBlock::RedactedReasoning { .. }
            | ContentBlock::ToolCall { .. }
            | ContentBlock::ToolResult { .. } => None,
        })
        .collect::<Vec<_>>()
        .join("")
}

fn collect_tool_calls(content: &[ContentBlock]) -> Vec<(String, String, Value)> {
    content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::ToolCall {
                id,
                name,
                arguments,
                ..
            } => Some((id.clone(), name.clone(), arguments.clone())),
            ContentBlock::Text { .. }
            | ContentBlock::Image { .. }
            | ContentBlock::Reasoning { .. }
            | ContentBlock::RedactedReasoning { .. }
            | ContentBlock::ToolResult { .. } => None,
        })
        .collect()
}

fn outcome_to_tool_content(outcome: ToolOutcome) -> (Value, bool) {
    match outcome {
        ToolOutcome::Ok { output, .. } => (output, false),
        ToolOutcome::Error { code, message } => (
            json!({ "error": { "code": code, "message": message } }),
            true,
        ),
    }
}
