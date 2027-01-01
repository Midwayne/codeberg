//! Multi-model decision router orchestrating validation, file evidence, caching, and attribution.

use std::sync::Arc;
use std::time::{Duration, Instant};

use codeberg_llm::{estimate_cost_usd, DecisionModelEntry, LlmProvider, TokenUsage};

use crate::tools::core::ToolCallContext;

use super::cache::{decision_fingerprint, DecisionCache};
use super::catalog::DecisionCatalog;
use super::efficiency::DecisionEfficiencyTracker;
use super::file_readers::DecisionFileReader;
use super::files::{prepare_decision_files, relevance_questions, validate_files};
use super::router_provider::{
    attach_auto_question_names, call_provider, hash_attachments, ProviderCall,
};
use super::types::{
    DecisionError, DecisionFileSummary, DecisionRequest, DecisionToolInput, DecisionToolResult,
};
use super::usage::{DecisionUsageRecord, DecisionUsageSink};
use super::validation::validate_request;

/// Default per-call timeout matching `agent/src/core/decisions/client.ts` (15 seconds).
pub const DEFAULT_DECISION_TIMEOUT: Duration = Duration::from_secs(15);

type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Coordinates catalog lookup, validation, file reading, caching, provider calls, and attribution.
pub struct DecisionRouter {
    catalog: DecisionCatalog,
    provider: Arc<dyn LlmProvider>,
    cache: Arc<DecisionCache>,
    efficiency: Arc<DecisionEfficiencyTracker>,
    file_reader: Option<Arc<dyn DecisionFileReader>>,
    usage_sink: Option<Arc<dyn DecisionUsageSink>>,
    env_lookup: Option<EnvLookup>,
    timeout: Duration,
    max_tokens: Option<u32>,
}

impl DecisionRouter {
    /// Creates a router using `catalog` and `provider` with default cache, timeout, and tracking.
    pub fn new(catalog: DecisionCatalog, provider: Arc<dyn LlmProvider>) -> Self {
        Self {
            catalog,
            provider,
            cache: Arc::new(DecisionCache::default()),
            efficiency: Arc::new(DecisionEfficiencyTracker::new()),
            file_reader: None,
            usage_sink: None,
            env_lookup: None,
            timeout: DEFAULT_DECISION_TIMEOUT,
            max_tokens: None,
        }
    }

    pub fn with_cache(mut self, cache: Arc<DecisionCache>) -> Self {
        self.cache = cache;
        self
    }

    pub fn with_file_reader(mut self, reader: Arc<dyn DecisionFileReader>) -> Self {
        self.file_reader = Some(reader);
        self
    }

    pub fn with_usage_sink(mut self, sink: Arc<dyn DecisionUsageSink>) -> Self {
        self.usage_sink = Some(sink);
        self
    }

    /// Overrides environment variable lookup for decision API keys (defaults to `std::env::var`).
    pub fn with_env_lookup<F>(mut self, lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String> + Send + Sync + 'static,
    {
        self.env_lookup = Some(Arc::new(lookup));
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }

    pub fn catalog(&self) -> &DecisionCatalog {
        &self.catalog
    }

    pub fn cache(&self) -> &Arc<DecisionCache> {
        &self.cache
    }

    pub fn efficiency(&self) -> &Arc<DecisionEfficiencyTracker> {
        &self.efficiency
    }

    /// Executes a validated decision request against the resolved model.
    pub async fn execute(
        &self,
        input: DecisionToolInput,
        ctx: &ToolCallContext,
    ) -> Result<DecisionToolResult, DecisionError> {
        if ctx.cancel.is_cancelled() {
            return Err(DecisionError::Cancelled);
        }

        let model = self.catalog.resolve(input.model.as_deref())?.clone();
        let (request, file_summaries, auto_questions) = self.prepare_request(&input, ctx).await?;
        validate_request(&request)?;

        let attachments_hash = hash_attachments(request.evidence.as_deref());
        let cache_key = decision_fingerprint(
            &model,
            &request,
            input.response_schema.as_ref(),
            &attachments_hash,
        );
        let scope = self
            .cache
            .scope_key(ctx.run_id.as_deref(), ctx.chat_id.as_deref());

        if let Some(ref sc) = scope {
            if let Some(cached) = self.cache.get(sc, &cache_key) {
                self.efficiency
                    .record_hit(&cached.answers, cached.usage.as_ref());

                return Ok(DecisionToolResult {
                    model: model.key,
                    answers: cached.answers,
                    usage: cached.usage,
                    cached: true,
                    files: attach_auto_question_names(file_summaries, &request, auto_questions),
                });
            }
        }

        let api_key = self.lookup_api_key(&model.api_key_env);
        let started = Instant::now();
        let result = call_provider(ProviderCall {
            catalog: &self.catalog,
            provider: self.provider.as_ref(),
            model: &model,
            request: &request,
            extra_schema: input.response_schema.as_ref(),
            timeout: self.timeout,
            max_tokens: self.max_tokens,
            api_key,
            ctx,
        })
        .await?;
        let latency_ms = started.elapsed().as_millis() as u64;

        self.efficiency
            .record_miss(&result.answers, result.usage.as_ref());
        self.record_usage(&model, &result.usage, ctx, latency_ms)
            .await;

        if let Some(ref sc) = scope {
            self.cache.insert(sc, &cache_key, result.clone());
        }

        Ok(DecisionToolResult {
            model: model.key,
            answers: result.answers,
            usage: result.usage,
            cached: false,
            files: attach_auto_question_names(file_summaries, &request, auto_questions),
        })
    }

    async fn prepare_request(
        &self,
        input: &DecisionToolInput,
        ctx: &ToolCallContext,
    ) -> Result<(DecisionRequest, Option<Vec<DecisionFileSummary>>, bool), DecisionError> {
        let auto_questions = input.questions.is_none();

        if let Some(raw_files) = &input.files {
            let normalized = validate_files(raw_files)?;
            let questions = input
                .questions
                .clone()
                .unwrap_or_else(|| relevance_questions(&normalized));
            let (req, summaries) = prepare_decision_files(
                &input.state,
                questions,
                &normalized,
                self.file_reader.as_deref(),
                ctx.cancel.clone(),
            )
            .await?;

            return Ok((req, Some(summaries), auto_questions));
        }

        let Some(questions) = input.questions.clone() else {
            return Err(DecisionError::InvalidRequest(
                "Decisions require 1–64 questions (or omit questions only with files)".to_owned(),
            ));
        };

        Ok((
            DecisionRequest {
                state: input.state.clone(),
                questions,
                evidence: None,
            },
            None,
            false,
        ))
    }

    async fn record_usage(
        &self,
        model: &DecisionModelEntry,
        usage: &Option<TokenUsage>,
        ctx: &ToolCallContext,
        latency_ms: u64,
    ) {
        let (Some(sink), Some(usage)) = (&self.usage_sink, usage) else {
            return;
        };

        let estimated_cost_usd = self
            .catalog
            .pricing_for(model)
            .and_then(|pricing| estimate_cost_usd(usage, pricing));

        let record = DecisionUsageRecord {
            model_key: model.key.clone(),
            provider: model.provider.clone(),
            model: model.model.clone(),
            project_id: ctx.project_id.clone(),
            chat_id: ctx.chat_id.clone(),
            run_id: ctx.run_id.clone(),
            usage: usage.clone(),
            estimated_cost_usd,
            latency_ms,
        };

        let _ = sink.record(record).await;
    }

    fn lookup_api_key(&self, env_name: &str) -> Option<String> {
        if env_name.trim().is_empty() {
            return None;
        }

        match &self.env_lookup {
            Some(lookup) => lookup(env_name),
            None => std::env::var(env_name).ok(),
        }
        .map(|val| val.trim().to_owned())
        .filter(|val| !val.is_empty())
    }
}
