//! LLM-driven Knowledge finding extraction backed by `codeberg_llm::LlmProvider`.

use std::sync::Arc;

use codeberg_llm::{ContentBlock, LlmProvider, Message, ModelRequest, ModelTarget, SystemBlock};
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::knowledge::extract_builder::build_artifact;
use crate::knowledge::extract_claims::validate_claims;
use crate::knowledge::extract_prompt::{
    build_extraction_prompt, build_extraction_system, parse_extraction_response, ExtractionAction,
    ExtractionInput,
};
use crate::knowledge::store::KnowledgeStore;
use crate::knowledge::types::{KnowledgeArtifact, KnowledgeCategory};
use crate::settings::LearningSettings;

/// Result of running one extraction pass over an interaction.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtractionOutcome {
    None { reason: String },
    Skipped { reason: String },
    Upserted(Box<KnowledgeArtifact>),
}

/// Extracts and grounds reusable codebase findings using any `LlmProvider`.
pub struct KnowledgeExtractor {
    provider: Arc<dyn LlmProvider>,
    target: ModelTarget,
}

impl KnowledgeExtractor {
    pub fn new(provider: Arc<dyn LlmProvider>, target: ModelTarget) -> Self {
        Self { provider, target }
    }

    /// Runs extraction against `input` and persists grounded updates into `store`.
    pub async fn extract(
        &self,
        input: &ExtractionInput,
        store: &KnowledgeStore,
        settings: &LearningSettings,
        cancel: CancellationToken,
    ) -> Result<ExtractionOutcome, LearningError> {
        if !settings.enabled || !settings.knowledge {
            return Err(LearningError::Paused(
                "Knowledge extraction is paused in settings.".into(),
            ));
        }

        let portable_active = settings.enabled && settings.knowledge && settings.portable;
        let request = ModelRequest {
            target: self.target.clone(),
            system: vec![SystemBlock::new(build_extraction_system(
                settings,
                portable_active,
            ))],
            messages: vec![Message::user_text(build_extraction_prompt(input))],
            tools: Vec::new(),
            reasoning_effort: None,
            max_tokens: Some(4_096),
            temperature: Some(0.0),
            response_format: None,
            cache_control: None,
            prompt_cache_key: None,
        };

        let response = self.provider.generate(request, cancel).await?;
        let raw_text = collect_text(&response.content);
        let parsed = parse_extraction_response(&raw_text)?;

        if parsed.action == ExtractionAction::None {
            return Ok(ExtractionOutcome::None {
                reason: parsed
                    .reason
                    .unwrap_or_else(|| "model_returned_none".to_owned()),
            });
        }

        let category = parsed.category.unwrap_or(KnowledgeCategory::Concepts);

        if !category.is_enabled(&settings.categories) {
            return Ok(ExtractionOutcome::Skipped {
                reason: format!("category '{}' is disabled", category.as_str()),
            });
        }

        let Some(claims) = validate_claims(parsed.claims.as_ref(), &input.observations) else {
            return Ok(ExtractionOutcome::Skipped {
                reason: "claims_not_grounded".to_owned(),
            });
        };

        let slug = parsed.slug.clone().unwrap_or_default();
        let prior = store.get(category, &slug)?;
        let artifact = build_artifact(input, &parsed, category, &slug, claims, prior.as_ref());
        let saved = store.upsert(artifact, true)?;

        Ok(ExtractionOutcome::Upserted(Box::new(saved)))
    }
}

fn collect_text(blocks: &[ContentBlock]) -> String {
    blocks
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
