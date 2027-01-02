//! Multi-step native Rust agent loop, liveness watchdogs, compaction, and evidence ledger.

pub mod compaction;
mod compaction_convert;
mod compaction_restore;
pub mod deadline;
mod deadline_prime;
pub mod error;
pub mod evidence;
pub mod history;
pub mod liveness;
mod loop_emit;
pub mod loop_runner;
pub mod options;
mod parallel_observe;
pub mod parallel_tools;
pub mod results;
pub mod step;
mod step_fold;
mod step_prepare;
pub mod turn_budget;

pub use compaction::{prepare_compacted_request, to_budget_request, CompactionContext};
pub use deadline::{open_live_stream, LiveModelStream};
pub use error::AgentLoopError;
pub use evidence::{dedupe_hits, EvidenceHit, EvidenceLedger, DEFAULT_LEDGER_MAX};
pub use history::{
    bound_transcript, summarize_within_window, summarize_within_window_with_timeout,
    SUMMARY_INPUT_CHARS, SUMMARY_TIMEOUT_SECS,
};
pub use liveness::{
    is_output_event, model_liveness_from_env, ModelLiveness, DEFAULT_IDLE_TIMEOUT_MS,
    DEFAULT_REQUEST_TIMEOUT_MS, DEFAULT_RETRY_BASE_MS, DEFAULT_TIMEOUT_RETRIES,
    MAX_RETRY_BACKOFF_MS,
};
pub use loop_runner::AgentLoop;
pub use options::{
    tool_timeout_from_env, ActiveToolsFilter, AgentLoopConfig, ContextReportHook, TurnOptions,
    DEFAULT_MAX_TOOL_CONCURRENCY, DEFAULT_SEARCH_K, DEFAULT_TOOL_TIMEOUT_MS,
};
pub use parallel_tools::{execute_tool_batch, ExecutedToolCall, PendingToolCall, ToolBatchOptions};
pub use results::{
    dedupe, to_performance, AgentEventSink, AgentRunResult, ChannelEventSink, RunPerformance,
    StepUsage, ToolObservation,
};
pub use step::{run_step, StepContext, StepOutcome};
pub use turn_budget::{final_step_messages, is_final_step, turn_max_steps, FINAL_ANSWER_REQUEST};
