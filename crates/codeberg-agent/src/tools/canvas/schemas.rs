//! JSON Schema definitions for the 7 canvas tools matching `agent/src/core/canvas/schemas.ts`.

use super::roles::ROLES;
use super::styles::{ARROWHEADS, ARROW_TYPES, FONT_NAMES};
use serde_json::{json, Map, Value};

pub(super) fn canvas_schema(operation: &str) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();

    if matches!(
        operation,
        "add" | "update" | "delete" | "clear" | "layout" | "scene"
    ) {
        properties.insert(
            "revision".to_owned(),
            json!({ "type": "integer", "minimum": 0 }),
        );
        required.push("revision");
    }

    if matches!(operation, "add" | "update") {
        let mut elem = element_schema();

        if operation == "update" {
            if let Some(obj) = elem.as_object_mut() {
                obj.insert("required".to_owned(), json!(["id"]));
            }
        }

        properties.insert(
            "elements".to_owned(),
            json!({ "type": "array", "minItems": 1, "maxItems": 500, "items": elem }),
        );
        required.push("elements");
    }

    if operation == "delete" {
        properties.insert(
            "ids".to_owned(),
            json!({ "type": "array", "items": { "type": "string" }, "minItems": 1 }),
        );
        required.push("ids");
    }

    if operation == "layout" {
        properties.insert(
            "mode".to_owned(),
            json!({ "type": "string", "enum": ["horizontal", "vertical", "flow", "flow-down"] }),
        );
    }

    if operation == "scene" {
        properties.insert(
            "scene".to_owned(),
            json!({
                "type": "object",
                "additionalProperties": false,
                "minProperties": 1,
                "properties": {
                    "background": { "type": "string" },
                    "grid": { "type": "boolean" },
                    "gridSize": { "type": "integer", "minimum": 5, "maximum": 100 },
                    "roughness": { "type": "integer", "enum": [0, 1, 2] },
                    "fontFamily": { "type": "string", "enum": FONT_NAMES },
                    "roundness": { "type": "string", "enum": ["sharp", "round"] },
                    "restyle": { "type": "boolean" }
                }
            }),
        );
        required.push("scene");
    }

    if operation == "get" {
        properties.insert("raw".to_owned(), json!({ "type": "boolean" }));
        properties.insert(
            "offset".to_owned(),
            json!({ "type": "integer", "minimum": 0 }),
        );
        properties.insert(
            "limit".to_owned(),
            json!({ "type": "integer", "minimum": 1, "maximum": 200 }),
        );
    }

    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn element_schema() -> Value {
    let mut heads: Vec<Value> = ARROWHEADS.iter().map(|s| json!(s)).collect();
    heads.push(Value::Null);

    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "id": { "type": "string" },
            "type": { "type": "string", "enum": ["rectangle", "ellipse", "diamond", "text", "arrow", "line", "freedraw", "image", "frame"] },
            "text": { "type": "string" },
            "from": { "type": "string" },
            "to": { "type": "string" },
            "x": { "type": "number" },
            "y": { "type": "number" },
            "width": { "type": "number", "minimum": 1 },
            "height": { "type": "number", "minimum": 1 },
            "role": { "type": "string", "enum": ROLES },
            "group": { "type": "string" },
            "groupIds": { "type": "array", "items": { "type": "string" } },
            "strokeColor": { "type": "string" },
            "backgroundColor": { "type": "string" },
            "strokeStyle": { "type": "string", "enum": ["solid", "dashed", "dotted"] },
            "fillStyle": { "type": "string", "enum": ["solid", "hachure", "cross-hatch", "zigzag"] },
            "strokeWidth": { "type": "number", "minimum": 1, "maximum": 8 },
            "roughness": { "type": "integer", "enum": [0, 1, 2] },
            "roundness": { "type": "string", "enum": ["sharp", "round"] },
            "opacity": { "type": "number", "minimum": 0, "maximum": 100 },
            "angle": { "type": "number" },
            "fontSize": { "type": "number", "minimum": 8, "maximum": 120 },
            "fontFamily": { "type": "string", "enum": FONT_NAMES },
            "textAlign": { "type": "string", "enum": ["left", "center", "right"] },
            "verticalAlign": { "type": "string", "enum": ["top", "middle", "bottom"] },
            "startArrowhead": { "type": ["string", "null"], "enum": heads },
            "endArrowhead": { "type": ["string", "null"], "enum": heads },
            "arrowType": { "type": "string", "enum": ARROW_TYPES },
            "points": { "type": "array", "minItems": 2, "maxItems": 2000 },
            "closed": { "type": "boolean" },
            "svg": { "type": "string" },
            "locked": { "type": "boolean" }
        }
    })
}
