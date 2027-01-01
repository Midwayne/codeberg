//! Subagent tool wrappers enforcing schedule and MCP activation isolation.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::tools::core::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use crate::tools::mcp_bridge::{McpActivationState, ScopedLoadMcpToolsExecutor, LOAD_MCP_TOOLS};

const SCHEDULE_RUN_TOOL: &str = "schedule_run";

/// Wraps `schedule_run` inside subagents so `after_tool_call_id` cannot be supplied.
struct SubagentScheduleRunTool {
    inner: Arc<dyn ToolExecutor>,
}

impl SubagentScheduleRunTool {
    fn new(inner: Arc<dyn ToolExecutor>) -> Self {
        Self { inner }
    }
}

#[async_trait]
impl ToolExecutor for SubagentScheduleRunTool {
    fn spec(&self) -> ToolSpec {
        let mut spec = self.inner.spec();

        if let Some(props) = spec
            .input_schema
            .get_mut("properties")
            .and_then(Value::as_object_mut)
        {
            props.remove("after_tool_call_id");
            props.remove("afterToolCallId");
        }

        spec
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        let has_after_call = args
            .get("after_tool_call_id")
            .is_some_and(|value| !value.is_null())
            || args
                .get("afterToolCallId")
                .is_some_and(|value| !value.is_null());

        if has_after_call {
            return ToolOutcome::error(
                "invalid_schedule_input",
                "Subagents cannot schedule a run with after_tool_call_id; use delay_seconds or run_at instead.",
            );
        }

        self.inner.execute(args, ctx).await
    }
}

/// Applies subagent-scoped wrappers to `schedule_run` and `load_mcp_tools` when present.
pub(super) fn wrap_subagent_tools(registry: &mut ToolRegistry) {
    if let Some(inner) = registry.get(SCHEDULE_RUN_TOOL) {
        registry.register(Arc::new(SubagentScheduleRunTool::new(inner)));
    }

    if registry.get(LOAD_MCP_TOOLS).is_some() {
        let scoped_loader =
            ScopedLoadMcpToolsExecutor::for_registry(registry, McpActivationState::new());
        registry.register(Arc::new(scoped_loader));
    }
}
