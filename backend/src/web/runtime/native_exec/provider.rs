//! Resolves `LlmProvider`, `ModelTarget`, pricing, and profile for native turns and tasks.

use std::env;
use std::path::Path;
use std::sync::Arc;

use codeberg_agent::budget::{profile_for, ModelProfile};
use codeberg_llm::{
    DemoProvider, GenaiProvider, LlmProvider, ModelPricing, ModelRegistry, ModelTarget,
    ReasoningEffort,
};
use serde_json::Value;

use crate::web::runtime::config::StandaloneEnv;

/// Fully resolved model routing, pricing, and client handle for one invocation.
pub(crate) struct ResolvedModel {
    pub provider: Arc<dyn LlmProvider>,
    pub target: ModelTarget,
    pub model_spec: String,
    pub model_key: String,
    pub pricing: Option<ModelPricing>,
    pub profile: ModelProfile,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub max_output_tokens: Option<u32>,
    pub registry: Option<Arc<ModelRegistry>>,
}

/// Resolves the model provider from `selection`, `<home>/models.yml`, or env defaults.
pub(crate) fn resolve_model(
    home: &Path,
    env_cfg: &StandaloneEnv,
    shared_genai: &Arc<GenaiProvider>,
    selection: Option<&Value>,
) -> Result<ResolvedModel, String> {
    let requested_key = selection
        .and_then(|sel| sel.get("key"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let requested_model = selection
        .and_then(|sel| sel.get("model"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let reasoning_effort = selection
        .and_then(|sel| sel.get("effort"))
        .and_then(Value::as_str)
        .and_then(parse_reasoning_effort);

    let explicit_spec = requested_key.or(requested_model);

    if let Some(spec) = explicit_spec.filter(|s| s.starts_with("demo:")) {
        return Ok(build_demo_model(spec, reasoning_effort));
    }

    if explicit_spec.is_none() && env_cfg.demo_mode && !home.join("models.yml").is_file() {
        let spec = env_cfg
            .default_model
            .as_deref()
            .filter(|s| s.starts_with("demo:"))
            .unwrap_or("demo:agent");

        return Ok(build_demo_model(spec, reasoning_effort));
    }

    let models_path = home.join("models.yml");

    if models_path.is_file() {
        return resolve_from_registry(
            &models_path,
            env_cfg,
            shared_genai,
            explicit_spec,
            requested_model,
            reasoning_effort,
        );
    }

    resolve_from_env_fallback(env_cfg, shared_genai, explicit_spec, reasoning_effort)
}

fn resolve_from_registry(
    models_path: &Path,
    env_cfg: &StandaloneEnv,
    shared_genai: &Arc<GenaiProvider>,
    explicit_spec: Option<&str>,
    requested_model: Option<&str>,
    reasoning_effort: Option<ReasoningEffort>,
) -> Result<ResolvedModel, String> {
    let registry = ModelRegistry::from_file(models_path).map_err(|err| err.to_string())?;
    let spec = select_registry_spec(&registry, env_cfg, explicit_spec, requested_model)?;

    let catalog_entry = registry
        .models()
        .iter()
        .find(|entry| entry.key == spec || entry.model == spec)
        .cloned();

    let target = registry
        .resolve_target(&spec)
        .map_err(|err| err.to_string())?;

    let model_key = catalog_entry
        .as_ref()
        .map(|entry| entry.key.clone())
        .unwrap_or_else(|| spec.clone());
    let model_spec = catalog_entry
        .as_ref()
        .map(|entry| entry.model.clone())
        .unwrap_or_else(|| format!("{}:{}", target.provider, target.model));
    let pricing = catalog_entry
        .as_ref()
        .and_then(|entry| entry.pricing.clone());
    let mut profile = profile_for(&model_spec);

    if let Some(entry) = &catalog_entry {
        if entry.context_window > 0 {
            profile.context_window = entry.context_window as usize;
        }
    }

    let provider: Arc<dyn LlmProvider> = if target.provider.eq_ignore_ascii_case("demo") {
        Arc::new(DemoProvider::from_env())
    } else {
        Arc::clone(shared_genai) as Arc<dyn LlmProvider>
    };

    Ok(ResolvedModel {
        provider,
        target,
        model_spec,
        model_key,
        pricing,
        profile,
        reasoning_effort,
        max_output_tokens: None,
        registry: Some(Arc::new(registry)),
    })
}

fn select_registry_spec(
    registry: &ModelRegistry,
    env_cfg: &StandaloneEnv,
    explicit_spec: Option<&str>,
    requested_model: Option<&str>,
) -> Result<String, String> {
    if let Some(spec) = explicit_spec.or(requested_model) {
        return Ok(spec.to_owned());
    }

    if let Some(preferred) = env_cfg.default_model.as_deref() {
        return Ok(preferred.to_owned());
    }

    if let Some(first) = registry.available_models(has_env).into_iter().next() {
        return Ok(first.key.clone());
    }

    if env_cfg.demo_mode {
        return Ok("demo:agent".to_owned());
    }

    Err("No available model in models.yml matches the configured API keys.".to_owned())
}

fn resolve_from_env_fallback(
    env_cfg: &StandaloneEnv,
    shared_genai: &Arc<GenaiProvider>,
    explicit_spec: Option<&str>,
    reasoning_effort: Option<ReasoningEffort>,
) -> Result<ResolvedModel, String> {
    let raw = explicit_spec
        .or(env_cfg.default_model.as_deref())
        .ok_or_else(|| {
            "No model configured. Set CODEBERG_MODEL (provider:model) or add models.yml.".to_owned()
        })?;

    let Some((provider_name, model_name)) = raw.split_once(':') else {
        return Err(format!(
            "Invalid model specification '{raw}'. Expected provider:model."
        ));
    };

    if provider_name.trim().is_empty() || model_name.trim().is_empty() {
        return Err(format!(
            "Invalid model specification '{raw}'. Expected provider:model."
        ));
    }

    if provider_name.eq_ignore_ascii_case("demo") {
        return Ok(build_demo_model(raw, reasoning_effort));
    }

    let target = ModelTarget {
        provider: provider_name.trim().to_owned(),
        model: model_name.trim().to_owned(),
        adapter: None,
        base_url: None,
        api_key_env: None,
        api_key: None,
        headers: Default::default(),
    };

    Ok(ResolvedModel {
        provider: Arc::clone(shared_genai) as Arc<dyn LlmProvider>,
        target,
        model_spec: raw.to_owned(),
        model_key: raw.to_owned(),
        pricing: None,
        profile: profile_for(raw),
        reasoning_effort,
        max_output_tokens: None,
        registry: None,
    })
}

fn build_demo_model(spec: &str, reasoning_effort: Option<ReasoningEffort>) -> ResolvedModel {
    let model_name = spec
        .split_once(':')
        .map(|(_, model)| model)
        .filter(|m| !m.is_empty())
        .unwrap_or("agent");

    ResolvedModel {
        provider: Arc::new(DemoProvider::from_env()),
        target: ModelTarget {
            provider: "demo".to_owned(),
            model: model_name.to_owned(),
            adapter: None,
            base_url: None,
            api_key_env: None,
            api_key: None,
            headers: Default::default(),
        },
        model_spec: format!("demo:{model_name}"),
        model_key: format!("demo:{model_name}"),
        pricing: None,
        profile: profile_for(spec),
        reasoning_effort,
        max_output_tokens: None,
        registry: None,
    }
}

pub(crate) fn parse_reasoning_effort(raw: &str) -> Option<ReasoningEffort> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => Some(ReasoningEffort::None),
        "minimal" => Some(ReasoningEffort::Minimal),
        "low" => Some(ReasoningEffort::Low),
        "medium" => Some(ReasoningEffort::Medium),
        "high" => Some(ReasoningEffort::High),
        "max" => Some(ReasoningEffort::Max),
        _ => None,
    }
}

pub(crate) fn has_env(name: &str) -> bool {
    env::var(name)
        .ok()
        .is_some_and(|value| !value.trim().is_empty())
}
