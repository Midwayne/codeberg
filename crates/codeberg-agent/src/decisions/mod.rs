//! Multi-model decision router, catalog, schema validation, file evidence, caching, and usage attribution.

mod cache;
mod catalog;
mod distribution;
mod efficiency;
mod errors;
mod file_readers;
mod files;
mod http_client;
mod http_parse;
mod router;
mod router_provider;
mod schema;
mod schema_keywords;
mod schema_validate;
mod tool;
mod types;
mod usage;
mod validation;

pub use cache::{
    decision_fingerprint, CacheScopePolicy, DecisionCache, DecisionCacheStats,
    DEFAULT_CACHE_MAX_ENTRIES, DEFAULT_CACHE_MAX_SCOPES, DEFAULT_CACHE_TTL,
};
pub use catalog::DecisionCatalog;
pub use distribution::normalize_distribution;
pub use efficiency::{
    DecisionDistributionStats, DecisionEfficiencySnapshot, DecisionEfficiencyTracker,
};
pub use errors::DecisionError;
pub use file_readers::{
    DecisionFileReader, LocalRootFileReader, NormalizedDecisionFile, RawFileExcerpt, ToolFileReader,
};
pub use files::{
    prepare_decision_files, relevance_questions, validate_files, MAX_FILES, MAX_FILE_CHARS,
    MAX_LINES, MAX_STATE_WITH_FILES,
};
pub use router::{DecisionRouter, DEFAULT_DECISION_TIMEOUT};
pub use schema::{ask_decision_model_input_schema, decision_output_json_schema};
pub use schema_validate::validate_value_against_schema;
pub use tool::{decision_tools, AskDecisionModelTool, ASK_DECISION_MODEL_TOOL};
pub use types::{
    DecisionAnswer, DecisionChoice, DecisionDistributionEntry, DecisionFile, DecisionFileSummary,
    DecisionQuestion, DecisionQuestionType, DecisionRequest, DecisionResult, DecisionToolInput,
    DecisionToolResult,
};
pub use usage::{DecisionUsageRecord, DecisionUsageSink, MemoryUsageSink};
pub use validation::{validate_answer, validate_request};
