use serde_json::{Map, Value};

const PORTABLE_APP_STATE_KEYS: [&str; 7] = [
    "viewBackgroundColor",
    "gridSize",
    "gridStep",
    "gridModeEnabled",
    "currentItemRoughness",
    "currentItemFontFamily",
    "currentItemRoundness",
];

/// Keep only portable scene preferences, dropping selections, collaborators, and viewport state.
pub(super) fn portable_app_state(state: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();

    for key in PORTABLE_APP_STATE_KEYS {
        if let Some(value) = state.get(key) {
            out.insert(key.to_owned(), value.clone());
        }
    }

    out
}

/// Sync arrow `customData.codeberg.{from, to}` from browser `startBinding` / `endBinding`.
pub(super) fn normalize_arrow_bindings(elements: &mut [Value]) {
    for element in elements {
        let Some(obj) = element.as_object_mut() else {
            continue;
        };

        if obj.get("type").and_then(Value::as_str) != Some("arrow") {
            continue;
        }

        let from = obj
            .get("startBinding")
            .and_then(Value::as_object)
            .and_then(|binding| binding.get("elementId"))
            .cloned();
        let to = obj
            .get("endBinding")
            .and_then(Value::as_object)
            .and_then(|binding| binding.get("elementId"))
            .cloned();

        let mut custom_data = obj
            .get("customData")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut codeberg = custom_data
            .get("codeberg")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        match from {
            Some(value) => {
                codeberg.insert("from".to_owned(), value);
            }
            None => {
                codeberg.remove("from");
            }
        }

        match to {
            Some(value) => {
                codeberg.insert("to".to_owned(), value);
            }
            None => {
                codeberg.remove("to");
            }
        }

        custom_data.insert("codeberg".to_owned(), Value::Object(codeberg));
        obj.insert("customData".to_owned(), Value::Object(custom_data));
    }
}
