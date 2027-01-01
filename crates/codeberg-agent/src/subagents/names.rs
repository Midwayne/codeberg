//! Canonical tool names reserved for subagents and main-agent-only controls.

/// Parallel subagent fan-out tool.
pub const RUN_SUBAGENTS_TOOL: &str = "run_subagents";

/// Single-subagent delegation tool.
pub const RUN_SUBAGENT_TOOL: &str = "run_subagent";

/// Follow-up tool continuing an existing subagent session.
pub const MESSAGE_SUBAGENT_TOOL: &str = "message_subagent";

/// All subagent delegation tools, excluded once nesting depth is exhausted.
pub const SUBAGENT_TOOL_NAMES: &[&str] =
    &[RUN_SUBAGENTS_TOOL, RUN_SUBAGENT_TOOL, MESSAGE_SUBAGENT_TOOL];

/// Context-budget tools reserved for the main agent.
pub const CONTEXT_CONTROL_TOOLS: &[&str] = &[
    "context_status",
    "context_compact",
    "context_clear",
    "compact_context",
    "clear_old_tool_results",
];

/// Tools only the main agent may call (never delegated to subagents).
pub const MAIN_ONLY_TOOLS: &[&str] = &["sleep_agent", "remember", "forget"];

/// Tools that start or mutate state and are stripped from read-only roles.
pub(crate) const ACTING_TOOLS: &[&str] = &[
    "run_script",
    "start_background_tool",
    "cancel_background_tool",
    "schedule_run",
    "cancel_scheduled_run",
];

/// Tool name prefixes whose members mutate state except the single listed reader.
pub(crate) const ACTING_PREFIXES: &[(&str, &str)] =
    &[("canvas_", "canvas_get"), ("browser_", "browser_sessions")];
