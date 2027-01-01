//! Static tool spec and strict plan validation for `search_bundle`.

use serde_json::{json, Value};

use crate::tools::core::ToolSpec;

/// Validated repo/query pair inside a `search_bundle` plan.
#[derive(Debug, Clone)]
pub struct BundleQuery {
    pub repo: String,
    pub query: String,
}

/// Returns the static descriptor for `search_bundle`.
pub fn search_bundle_spec() -> ToolSpec {
    ToolSpec {
        name: "search_bundle".to_owned(),
        description: concat!(
            "Experimental read-only evidence bundle. Search up to four explicit repository/query pairs, ",
            "collect matching symbols, and fetch selected indexed chunks in one call. ",
            "Results and failures share a bounded output."
        )
        .to_owned(),
        input_schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["queries"],
            "properties": {
                "queries": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 4,
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["repo", "query"],
                        "properties": {
                            "repo": { "type": "string", "minLength": 1, "maxLength": 128 },
                            "query": { "type": "string", "minLength": 1, "maxLength": 1000 }
                        }
                    }
                }
            }
        }),
        read_only: true,
        title: Some("Search bundle".to_owned()),
    }
}

/// Validates that `args` specifies one to four bounded `{ repo, query }` pairs.
pub fn validate_plan(args: &Value) -> Result<Vec<BundleQuery>, String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "Expected an object with a `queries` array.".to_owned())?;

    if obj.keys().any(|key| key != "queries") {
        return Err("Expected one to four repository/query pairs.".to_owned());
    }

    let rows = obj
        .get("queries")
        .and_then(Value::as_array)
        .filter(|rows| (1..=4).contains(&rows.len()))
        .ok_or_else(|| "Expected one to four repository/query pairs.".to_owned())?;

    let mut plan = Vec::with_capacity(rows.len());

    for row in rows {
        let entry = row.as_object().ok_or_else(invalid_item_msg)?;

        if entry.keys().any(|key| key != "repo" && key != "query") {
            return Err(invalid_item_msg());
        }

        let repo = entry
            .get("repo")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty() && s.chars().count() <= 128)
            .ok_or_else(invalid_item_msg)?;
        let query = entry
            .get("query")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty() && s.chars().count() <= 1_000)
            .ok_or_else(invalid_item_msg)?;

        plan.push(BundleQuery {
            repo: repo.to_owned(),
            query: query.to_owned(),
        });
    }

    Ok(plan)
}

fn invalid_item_msg() -> String {
    "Each search needs a repository key and a query of at most 1,000 characters.".to_owned()
}
