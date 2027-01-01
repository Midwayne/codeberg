//! `ModelRegistry` loading `models.yml` via `serde-saphyr` and resolving `ModelTarget`s.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::error::LlmError;
use crate::registry_decisions::{parse_decision_models, parse_default_decision};
use crate::registry_model::parse_catalog_model;
use crate::registry_provider::{is_valid_provider_name, parse_provider_entry, provider_available};
use crate::registry_types::{CatalogModel, DecisionModelEntry, ProviderEntry};
use crate::types::ModelTarget;

/// Parsed and validated representation of `models.yml`.
#[derive(Debug, Clone, Default)]
pub struct ModelRegistry {
    providers: BTreeMap<String, ProviderEntry>,
    models: Vec<CatalogModel>,
    decision_models: Vec<DecisionModelEntry>,
    default_decision: Option<String>,
}

impl ModelRegistry {
    /// Reads and validates a `models.yml` file from disk.
    pub fn from_file(path: &Path) -> Result<Self, LlmError> {
        let content = fs::read_to_string(path).map_err(|err| {
            LlmError::Configuration(format!(
                "cannot read models.yml at {}: {err}",
                path.display()
            ))
        })?;

        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
        Self::from_yaml(&content, base_dir)
    }

    /// Parses and validates `models.yml`, resolving relative instruction paths against `base_dir`.
    pub fn from_yaml(yaml: &str, base_dir: &Path) -> Result<Self, LlmError> {
        let root: Value = serde_saphyr::from_str(yaml)
            .map_err(|err| LlmError::Configuration(format!("invalid models.yml YAML: {err}")))?;

        let root_obj = root.as_object().ok_or_else(|| {
            LlmError::Configuration("models.yml root must be a mapping".to_owned())
        })?;

        let providers_obj = root_obj
            .get("providers")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                LlmError::Configuration("models.yml must contain providers with models".to_owned())
            })?;

        let mut registry = Self::default();

        for (provider_name, raw_def) in providers_obj {
            if !is_valid_provider_name(provider_name) {
                return Err(LlmError::Configuration(format!(
                    "invalid provider in models.yml: {provider_name}"
                )));
            }

            let def = raw_def.as_object().ok_or_else(|| {
                LlmError::Configuration(format!(
                    "invalid provider definition in models.yml: {provider_name}"
                ))
            })?;

            registry.parse_provider_section(provider_name, def, base_dir)?;
        }

        if registry.models.is_empty() {
            return Err(LlmError::Configuration(
                "models.yml must define at least one model".to_owned(),
            ));
        }

        registry.default_decision =
            parse_default_decision(&registry.decision_models, root_obj.get("decisions"))?;
        Ok(registry)
    }

    pub fn providers(&self) -> impl Iterator<Item = &ProviderEntry> {
        self.providers.values()
    }

    pub fn provider(&self, name: &str) -> Option<&ProviderEntry> {
        self.providers.get(name)
    }

    pub fn models(&self) -> &[CatalogModel] {
        &self.models
    }

    pub fn decision_models(&self) -> &[DecisionModelEntry] {
        &self.decision_models
    }

    pub fn default_decision(&self) -> Option<&str> {
        self.default_decision.as_deref()
    }

    pub fn available_models<F>(&self, has_env: F) -> Vec<&CatalogModel>
    where
        F: Fn(&str) -> bool,
    {
        self.models
            .iter()
            .filter(|m| provider_available(&self.providers, &m.provider, &has_env))
            .collect()
    }

    pub fn available_decision_models<F>(&self, has_env: F) -> Vec<&DecisionModelEntry>
    where
        F: Fn(&str) -> bool,
    {
        self.decision_models
            .iter()
            .filter(|m| has_env(&m.api_key_env))
            .collect()
    }

    /// Resolves a model key (`provider:id`) or wire spec (`provider:model`) into a `ModelTarget`.
    pub fn resolve_target(&self, spec: &str) -> Result<ModelTarget, LlmError> {
        if let Some(entry) = self
            .models
            .iter()
            .find(|m| m.key == spec || m.model == spec)
        {
            return Ok(self.target_for(&entry.provider, &entry.wire_model));
        }

        let Some((provider_name, model_name)) = spec.split_once(':') else {
            return Err(LlmError::Configuration(format!(
                "unknown model spec '{spec}' (expected provider:model)"
            )));
        };

        if provider_name.trim().is_empty() || model_name.trim().is_empty() {
            return Err(LlmError::Configuration(format!(
                "invalid model spec '{spec}'"
            )));
        }

        Ok(self.target_for(provider_name, model_name))
    }

    fn target_for(&self, provider_name: &str, wire_model: &str) -> ModelTarget {
        let provider = self.providers.get(provider_name);

        ModelTarget {
            provider: provider_name.to_owned(),
            model: wire_model.to_owned(),
            adapter: provider.and_then(|p| p.adapter),
            base_url: provider.and_then(|p| p.base_url.clone()),
            api_key_env: provider.and_then(|p| p.api_key_env.clone()),
            api_key: None,
            headers: provider.map(|p| p.headers.clone()).unwrap_or_default(),
        }
    }

    fn parse_provider_section(
        &mut self,
        provider_name: &str,
        def: &serde_json::Map<String, Value>,
        base_dir: &Path,
    ) -> Result<(), LlmError> {
        self.providers.insert(
            provider_name.to_owned(),
            parse_provider_entry(provider_name, def)?,
        );

        let has_decisions = def.contains_key("decision_models");

        if let Some(models_val) = def.get("models") {
            let models_map = models_val.as_object().ok_or_else(|| {
                LlmError::Configuration(format!(
                    "models.yml provider {provider_name} must define models"
                ))
            })?;

            for (id, raw_model) in models_map {
                self.models
                    .push(parse_catalog_model(provider_name, id, raw_model, base_dir)?);
            }
        } else if !has_decisions {
            return Err(LlmError::Configuration(format!(
                "models.yml provider {provider_name} must define models"
            )));
        }

        if let Some(dec_val) = def.get("decision_models") {
            self.decision_models
                .extend(parse_decision_models(provider_name, def, dec_val)?);
        }

        Ok(())
    }
}
