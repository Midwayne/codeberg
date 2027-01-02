//! Scoped subagent execution, parallel fan-out, live progress streaming, and transcript recovery.

mod config;
mod driver;
mod driver_helpers;
mod interrupted;
mod names;
mod progress;
mod prompt;
mod report;
mod roles;
mod runner;
mod session_exec;
mod store;
mod tool_schemas;
mod tool_wrappers;
mod tools;
mod transcript;

pub use config::{subagent_max_steps_from_env, SubagentConfig, SubagentError};
pub use driver::{DriverOutput, DriverRequest, LlmSubagentDriver, StepDriver};
pub use interrupted::{
    interrupted_subagent_output, mark_interrupted_reports, INTERRUPTED_REPORT_ERROR,
};
pub use names::{
    CONTEXT_CONTROL_TOOLS, MAIN_ONLY_TOOLS, MESSAGE_SUBAGENT_TOOL, RUN_SUBAGENTS_TOOL,
    RUN_SUBAGENT_TOOL, SUBAGENT_TOOL_NAMES,
};
pub use progress::{emit_progress_chunk, ProgressEvent, SubagentProgressHandle};
pub use prompt::{subagent_system_prompt, OfferedTools, FINAL_REPORT_REQUEST};
pub use report::{
    activity_label, preview_once, SubagentReport, SubagentStatus, SubagentUsage, PREVIEW_CHARS,
};
pub use roles::{derive_role_tools, RoleCatalog, RoleSpec, SubagentRole};
pub use runner::{run_turns_with_progress, SubagentRuntime, SubagentTurn};
pub use session_exec::send_to_session;
pub use store::{SubagentChatScope, SubagentScopes, SubagentSession, SubagentStore};
pub use tools::{subagent_tools, MessageSubagentTool, RunSubagentTool, RunSubagentsTool};
pub use transcript::{
    is_job_id, is_valid_agent_id, restore_session, save_transcript, unknown_subagent_error,
    SavedTranscript,
};
