//! Decision model catalog built from `codeberg_llm::ModelRegistry`.

use std::collections::BTreeMap;

use codeberg_llm::{DecisionModelEntry, ModelPricing, ModelRegistry, ModelTarget, ProviderEntry};

use super::types::DecisionError;

/// Available decision models and provider metadata derived from `ModelRegistry`.
#[derive(Debug, Clone, Default)]
pub struct DecisionCatalog {
    models: Vec<DecisionModelEntry>,
    default_key: Option<String>,
    providers: BTreeMap<String, ProviderEntry>,
    pricing: BTreeMap<String, ModelPricing>,
}

impl DecisionCatalog {
    /// Builds a catalog retaining only decision models whose `api_key_env` passes `has_env`.
    pub fn from_registry<F>(registry: &ModelRegistry, has_env: F) -> Self
    where
        F: Fn(&str) -> bool,
    {
        let models: Vec<DecisionModelEntry> = registry
            .available_decision_models(&has_env)
            .into_iter()
            .cloned()
            .collect();

        Self::assemble(registry, models)
    }

    /// Builds a catalog containing every declared decision model without env filtering.
    pub fn from_registry_all(registry: &ModelRegistry) -> Self {
        Self::assemble(registry, registry.decision_models().to_vec())
    }

    fn assemble(registry: &ModelRegistry, models: Vec<DecisionModelEntry>) -> Self {
        let default_key = registry
            .default_decision()
            .filter(|key| models.iter().any(|entry| entry.key == *key))
            .map(str::to_owned);

        let providers = registry
            .providers()
            .map(|entry| (entry.name.clone(), entry.clone()))
            .collect();

        let pricing = registry
            .models()
            .iter()
            .filter_map(|model| {
                model.pricing.as_ref().map(|p| {
                    (
                        format!("{}:{}", model.provider, model.wire_model),
                        p.clone(),
                    )
                })
            })
            .collect();

        Self {
            models,
            default_key,
            providers,
            pricing,
        }
    }

    /// Registers explicit per-decision-model pricing for cost attribution.
    pub fn with_pricing(mut self, model_key: impl Into<String>, pricing: ModelPricing) -> Self {
        self.pricing.insert(model_key.into(), pricing);
        self
    }

    /// Returns all available decision model entries.
    pub fn models(&self) -> &[DecisionModelEntry] {
        &self.models
    }

    /// Returns the active default decision model key, if available.
    pub fn default_key(&self) -> Option<&str> {
        self.default_key.as_deref()
    }

    /// Resolves an explicit model key, or the configured default when `requested` is `None`.
    pub fn resolve(&self, requested: Option<&str>) -> Result<&DecisionModelEntry, DecisionError> {
        let key = match requested {
            Some(explicit) if !explicit.trim().is_empty() => explicit.trim(),
            Some(_) => {
                return Err(DecisionError::ModelNotFound(
                    "empty decision model key".to_owned(),
                ));
            }
            None => self
                .default_key
                .as_deref()
                .ok_or(DecisionError::ModelUnavailable)?,
        };

        self.models
            .iter()
            .find(|entry| entry.key == key)
            .ok_or_else(|| DecisionError::ModelNotFound(key.to_owned()))
    }

    /// Converts a `DecisionModelEntry` into a `codeberg_llm::ModelTarget` for `LlmProvider`.
    pub fn to_model_target(&self, entry: &DecisionModelEntry) -> ModelTarget {
        let provider = self.providers.get(&entry.provider);

        ModelTarget {
            provider: entry.provider.clone(),
            model: entry.model.clone(),
            adapter: provider.and_then(|p| p.adapter),
            base_url: provider.and_then(|p| p.base_url.clone()),
            api_key_env: Some(entry.api_key_env.clone()),
            api_key: None,
            headers: provider.map(|p| p.headers.clone()).unwrap_or_default(),
        }
    }

    /// Looks up configured pricing for `entry`, checking exact key then `provider:model`.
    pub fn pricing_for(&self, entry: &DecisionModelEntry) -> Option<&ModelPricing> {
        self.pricing.get(&entry.key).or_else(|| {
            self.pricing
                .get(&format!("{}:{}", entry.provider, entry.model))
        })
    }
}
