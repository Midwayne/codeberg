//! LLM provider abstraction backed by the OSS `genai` crate, offline `DemoProvider`,
//! and unified `models.yml` catalog resolution.

pub mod demo;
pub mod demo_answer;
pub mod demo_prompts;
pub mod error;
pub mod events;
pub mod genai_adapter;
pub mod pricing;
pub mod provider;
pub mod registry;
pub mod registry_types;
pub mod target;
pub mod target_resolver;
pub mod types;

mod demo_script;
mod demo_stream;
mod genai_parts;
mod genai_request;
mod genai_stream;
mod genai_stream_thoughts;
mod genai_stream_tools;
mod registry_decisions;
mod registry_model;
mod registry_overrides;
mod registry_provider;
mod registry_yaml;
mod target_auth;
mod target_headers;

pub use demo::DemoProvider;
pub use error::{classify_genai_error, sanitize_error_message, LlmError};
pub use events::{
    FinishReason, JsonSchemaFormat, ModelEvent, ModelRequest, ModelResponse, TokenUsage,
    ToolDefinition,
};
pub use genai_adapter::GenaiProvider;
pub use pricing::{estimate_cost_usd, estimate_optional_cost_usd, parse_pricing, ModelPricing};
pub use provider::{collect_stream, insert_redacted_reasoning, LlmProvider, ModelEventStream};
pub use registry::ModelRegistry;
pub use registry_types::{
    CatalogModel, DecisionApi, DecisionModelEntry, ModelInput, ModelOverrides, ModelTier,
    ProviderEntry,
};
pub use target_resolver::{normalize_base_url, resolve_target, ClientCacheKey, ResolvedTarget};
pub use types::{
    AdapterPreference, CacheControl, ContentBlock, Message, ModelTarget, ReasoningEffort, Role,
    SystemBlock,
};

/// Builds a default `genai::Client` for upstream provider calls.
pub fn default_genai_client() -> Result<genai::Client, LlmError> {
    genai::Client::builder()
        .with_web_config(
            genai::WebConfig::default().with_connect_timeout(std::time::Duration::from_secs(30)),
        )
        .build()
        .map_err(LlmError::from)
}
