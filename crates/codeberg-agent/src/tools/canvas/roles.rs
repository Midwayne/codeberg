//! Semantic shape role presets matching `agent/src/core/canvas/roles.ts`.

use super::error::{CanvasError, CanvasResult};

/// Coordinated semantic role names exposed in tool schemas and styling.
pub const ROLES: [&str; 12] = [
    "service",
    "component",
    "datastore",
    "queue",
    "external",
    "actor",
    "decision",
    "step",
    "error",
    "note",
    "title",
    "boundary",
];

/// Visual defaults attached to one semantic role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleStyle {
    pub element_type: &'static str,
    pub stroke_color: &'static str,
    pub background_color: &'static str,
    pub stroke_style: Option<&'static str>,
    pub stroke_width: Option<u32>,
    pub font_size: Option<u32>,
}

/// Resolve an optional role name to its coordinated shape, color, and line style.
pub fn role_style(role: Option<&str>) -> CanvasResult<Option<RoleStyle>> {
    let Some(name) = role else {
        return Ok(None);
    };

    let style = match name {
        "service" => RoleStyle {
            element_type: "rectangle",
            stroke_color: "#1864ab",
            background_color: "#d0ebff",
            stroke_style: None,
            stroke_width: None,
            font_size: None,
        },
        "component" => RoleStyle {
            element_type: "rectangle",
            stroke_color: "#5f3dc4",
            background_color: "#e5dbff",
            stroke_style: None,
            stroke_width: None,
            font_size: None,
        },
        "datastore" => RoleStyle {
            element_type: "ellipse",
            stroke_color: "#2b8a3e",
            background_color: "#d3f9d8",
            stroke_style: None,
            stroke_width: None,
            font_size: None,
        },
        "queue" => RoleStyle {
            element_type: "rectangle",
            stroke_color: "#0b7285",
            background_color: "#c5f6fa",
            stroke_style: None,
            stroke_width: None,
            font_size: None,
        },
        "external" => RoleStyle {
            element_type: "rectangle",
            stroke_color: "#495057",
            background_color: "#f1f3f5",
            stroke_style: Some("dashed"),
            stroke_width: None,
            font_size: None,
        },
        "actor" => RoleStyle {
            element_type: "ellipse",
            stroke_color: "#d9480f",
            background_color: "#ffe8cc",
            stroke_style: None,
            stroke_width: None,
            font_size: None,
        },
        "decision" => RoleStyle {
            element_type: "diamond",
            stroke_color: "#e67700",
            background_color: "#fff3bf",
            stroke_style: None,
            stroke_width: None,
            font_size: None,
        },
        "step" => RoleStyle {
            element_type: "rectangle",
            stroke_color: "#343a40",
            background_color: "#f8f9fa",
            stroke_style: None,
            stroke_width: None,
            font_size: None,
        },
        "error" => RoleStyle {
            element_type: "rectangle",
            stroke_color: "#c92a2a",
            background_color: "#ffe3e3",
            stroke_style: None,
            stroke_width: None,
            font_size: None,
        },
        "note" => RoleStyle {
            element_type: "rectangle",
            stroke_color: "#e8590c",
            background_color: "#fff9db",
            stroke_style: None,
            stroke_width: Some(1),
            font_size: Some(16),
        },
        "title" => RoleStyle {
            element_type: "text",
            stroke_color: "#1e1e1e",
            background_color: "transparent",
            stroke_style: None,
            stroke_width: None,
            font_size: Some(32),
        },
        "boundary" => RoleStyle {
            element_type: "rectangle",
            stroke_color: "#868e96",
            background_color: "#f8f9fa",
            stroke_style: Some("dashed"),
            stroke_width: Some(1),
            font_size: Some(18),
        },
        _ => {
            return Err(CanvasError::InvalidRequest(format!(
                "Unknown canvas role: {name}. Use one of {}.",
                ROLES.join(", ")
            )));
        }
    };

    Ok(Some(style))
}
