//! Request token estimation, budget planning, stale tool-output clearing, and compaction.

mod breakdown;
mod checkpoints;
mod clear;
mod compact;
mod estimate;
mod plan;
mod profile;
mod snapshot;
mod split;
mod types;
mod usage;

pub use breakdown::{
    context_report, ContextBreakdown, ContextCounts, ContextRequestReport, ContextUsageReport,
    SystemDescription,
};
pub use checkpoints::{history_archives_resolve, RequestCheckpoint, RequestCheckpoints};
pub use clear::{
    clear_old_tool_results, is_cleared_text, output_text, CLEARED_PREFIX, CLEAR_TRIGGER,
    CURRENT_TURN_TRIGGER, MIN_CLEAR_CHARS, SUMMARY_SOON,
};
pub use compact::{
    archive_and_compact, compact_request_with_checkpoint, BudgetError, CompactedRequest,
};
pub use estimate::{
    canonical_json, estimate_message, estimate_request, estimate_schemas, estimate_tokens,
    fingerprint_message, part_tokens, prefix_hashes, prompt_fingerprints, schema_key, sha256_hex,
};
pub use plan::{
    clear_plan, last_user_index, request_limits, ClearOptions, RequestLimits, CLEAR_BLOCK,
    KEEP_RESULTS,
};
pub use profile::{
    budget_window, history_budget, profile_for, profile_for_env, prune_budget, CacheStrategy,
    ModelProfile, DEFAULT_MAX_OUTPUT_TOKENS, DEFAULT_WORKING_WINDOW, HISTORY_BUDGET_FRACTION,
    PRUNE_BUDGET_FRACTION,
};
pub use snapshot::{context_snapshot, ContextSnapshot, ResultInfo, ResultState};
pub use split::{evaluate_compaction, split_request, CompactSplit, CompactionDecision};
pub use types::{
    BudgetFileData, BudgetMessage, BudgetPart, BudgetRequest, BudgetRole, BudgetToolOutput,
    ModelUsage,
};
pub use usage::RequestUsage;
