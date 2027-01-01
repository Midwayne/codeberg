//! Re-exports for local view route handlers.
pub(crate) use super::canvas_api::{handle_canvas_route, handle_canvas_settings};
pub(crate) use super::extensions_api::handle_extensions;
pub(crate) use super::themes_api::{handle_theme_generate, handle_themes_settings};
pub(crate) use super::usage_api::handle_usage;
