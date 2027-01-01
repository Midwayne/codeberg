//! Typed catalog entries loaded from `models.yml`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::pricing::ModelPricing;
use crate::types::{AdapterPreference, ReasoningEffort};

/// Input modalities accepted by a catalog model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelInput {
    Text,
    Vision,
    Audio,
    Video,
    Pdf,
}

/// Optional per-model tier override from `models.yml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelTier {
    Fast,
    Standard,
    Capable,
}

/// Optional per-model execution overrides from `models.yml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<ModelTier>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_batch: Option<bool>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_output_limit: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_file: Option<PathBuf>,
}

/// Provider-level configuration shared across models in `models.yml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEntry {
    pub name: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<AdapterPreference>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,

    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

/// Normalized chat/agent model entry parsed from `models.yml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    pub key: String,
    pub model: String,
    pub wire_model: String,
    pub provider: String,
    pub label: String,
    pub context_window: u64,
    pub efforts: Vec<ReasoningEffort>,
    pub inputs: Vec<ModelInput>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<ModelPricing>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<ModelOverrides>,
}

/// Decision API protocol kind declared in `models.yml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecisionApi {
    OpenAi,
    SystemOne,
    Cloudflare,
}

/// Normalized decision model entry parsed from `models.yml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionModelEntry {
    pub key: String,
    pub provider: String,
    pub model: String,
    pub label: String,
    pub api: DecisionApi,
    pub endpoint: String,
    pub api_key_env: String,
}
