//! `ToolExecutor` wrapper exposing `ask_decision_model`.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolSpec};

use super::router::DecisionRouter;
use super::schema::ask_decision_model_input_schema;
use super::schema_validate::validate_value_against_schema;
use super::types::DecisionToolInput;

/// Canonical tool name for structured decision model calls.
pub const ASK_DECISION_MODEL_TOOL: &str = "ask_decision_model";

/// Tool executor delegating bounded structured judgments to a `DecisionRouter`.
pub struct AskDecisionModelTool {
    router: Arc<DecisionRouter>,
}

impl AskDecisionModelTool {
    /// Creates an `ask_decision_model` tool backed by `router`.
    pub fn new(router: Arc<DecisionRouter>) -> Self {
        Self { router }
    }
}

#[async_trait]
impl ToolExecutor for AskDecisionModelTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: ASK_DECISION_MODEL_TOOL.to_owned(),
            title: Some("Ask decision model".to_owned()),
            description: "Ask a decision model for bounded predicate, choice, or score judgments. \
                Pass files to inspect repository-relative ranges without returning raw source \
                bodies into the caller's context. Omit questions with files for automatic \
                per-file relevance probabilities."
                .to_owned(),
            input_schema: ask_decision_model_input_schema(),
            read_only: true,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        if let Err(err) = validate_value_against_schema(&args, &ask_decision_model_input_schema()) {
            return ToolOutcome::error(err.code(), err.to_string());
        }

        let input: DecisionToolInput = match serde_json::from_value(args) {
            Ok(parsed) => parsed,
            Err(err) => {
                return ToolOutcome::error(
                    "invalid_decision_request",
                    format!("Invalid ask_decision_model arguments: {err}"),
                );
            }
        };

        match self.router.execute(input, ctx).await {
            Ok(result) => match serde_json::to_value(result) {
                Ok(value) => ToolOutcome::ok(value),
                Err(err) => ToolOutcome::error(
                    "invalid_decision_response",
                    format!("Failed to serialize decision result: {err}"),
                ),
            },
            Err(err) => ToolOutcome::error(err.code(), err.to_string()),
        }
    }
}

/// Returns `ask_decision_model` bound to `router`.
pub fn decision_tools(router: Arc<DecisionRouter>) -> Vec<Arc<dyn ToolExecutor>> {
    vec![Arc::new(AskDecisionModelTool::new(router))]
}
