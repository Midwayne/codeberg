//! Resolve private saved choices against provider-filtered browser defaults.
//! The agent owns provider availability and YAML validation.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Deserialize, Serialize)]
struct Selection {
    key: String,
    effort: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalog {
    models: Vec<Value>,
    decision_models: Vec<Value>,
    decisions: Option<String>,
    chat: Selection,
    learning: Selection,
}

impl ModelCatalog {
    pub fn resolve(&self, saved: &Value) -> Value {
        json!({
            "models": self.models,
            "decisionModels": self.decision_models,
            "decisions": self.decision(saved.get("decisions")),
            "chat": self.required(&saved["chat"], &self.chat),
            "learning": self.required(&saved["learning"], &self.learning),
            "summary": self.optional(&saved["summary"]),
            "judge": self.switched(&saved["judge"]),
            "subagents": self.switched(&saved["subagents"]),
        })
    }

    fn decision(&self, saved: Option<&Value>) -> Option<&str> {
        let key = match saved {
            None => self.decisions.as_deref()?,
            Some(value) => value.as_str()?,
        };

        self.decision_models
            .iter()
            .find(|model| model["key"] == key)?["key"]
            .as_str()
    }

    fn required(&self, saved: &Value, fallback: &Selection) -> Value {
        let selected = match saved["key"].as_str() {
            Some(key) => self.selection("key", key, &saved["effort"]),
            None => self.legacy(saved),
        };

        selected.unwrap_or_else(|| json!(fallback))
    }

    // Old files used either a wire name or a stable key in the model field.
    // Multiple entries may share a wire name but allow different efforts.
    fn legacy(&self, saved: &Value) -> Option<Value> {
        let name = saved["model"].as_str()?;
        let effort = &saved["effort"];

        self.selection("model", name, effort)
            .or_else(|| self.selection("key", name, effort))
    }

    fn switched(&self, saved: &Value) -> Value {
        json!({
            "enabled": saved["enabled"].as_bool().unwrap_or(true),
            "model": self.optional(&saved["model"]),
        })
    }

    fn optional(&self, saved: &Value) -> Option<Value> {
        self.selection("key", saved["key"].as_str()?, &saved["effort"])
    }

    fn selection(&self, field: &str, name: &str, effort: &Value) -> Option<Value> {
        let effort = effort.as_str()?;
        let model = self.models.iter().find(|model| {
            model[field] == name
                && model["efforts"]
                    .as_array()
                    .is_some_and(|efforts| efforts.iter().any(|item| item == effort))
        })?;

        Some(json!({ "key": model["key"], "effort": effort }))
    }
}
