//! Local Excalidraw v2 canvas engine compatible with `backend/src/local_views/canvas`.

pub mod connections;
mod connections_labels;
pub mod describe;
pub mod elements;
mod elements_defaults;
pub mod error;
pub mod groups;
pub mod issues;
pub mod labels;
pub mod layout;
mod layout_place;
pub mod levels;
pub mod media;
pub mod mutations;
pub mod paths;
pub mod recovery;
pub mod roles;
pub mod scene;
mod schemas;
pub mod sizing;
pub mod storage;
mod storage_lock;
pub mod store;
mod store_io;
mod store_view;
pub mod styles;
mod styles_convert;
pub mod tools;
pub mod types;
pub mod update;
pub mod validation;
mod validation_rules;

#[cfg(test)]
mod tests_mutate;
#[cfg(test)]
mod tests_store;

pub use error::{CanvasError, CanvasResult};
pub use issues::{find_issues, CanvasIssue};
pub use layout::layout;
pub use mutations::mutate;
pub use recovery::CanvasRecovery;
pub use roles::{role_style, RoleStyle, ROLES};
pub use sizing::{inner_width, label_fits, shape_size, text_box, wrap_lines, TextBox};
pub use storage::{compute_etag, now_iso8601, with_canvas_lock};
pub use store::CanvasStore;
pub use styles::{font_id, font_name, roundness_for, scene_defaults, SceneDefaults};
pub use tools::{canvas_tool_specs, execute_canvas_tool, CanvasToolSpec};
pub use types::{
    is_valid_session_id, valid_canvas_name, CanvasSettings, CodebergData, Element, ElementInput,
    Mutation, Scene, SceneInput,
};
pub use validation::{
    normalize_arrow_bindings, portable_app_state, validate_scene, validate_scene_value,
    CANVAS_JSON_LIMIT, MAX_SAFE_INTEGER,
};
