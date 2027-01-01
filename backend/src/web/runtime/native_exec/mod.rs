//! Native in-process execution runtime backed by `codeberg-llm`, `codeberg-agent`, and `codeberg-mcp`.

pub(crate) mod attachments;
pub(crate) mod context_stats;
pub(crate) mod executor;
pub(crate) mod messages;
pub(crate) mod messages_convert;
pub(crate) mod prompt_families;
pub(crate) mod provider;
pub(crate) mod tasks;
pub(crate) mod tools;
pub(crate) mod tools_canvas_web;
pub(crate) mod tools_extra;
pub(crate) mod tools_local;
pub(crate) mod tools_mcp;
pub(crate) mod tools_subagents;
pub(crate) mod usage;

pub(crate) use executor::NativeRunExecutor;
pub(crate) use tasks::{run_native_theme, NativeCodebaseStudyRunner};
