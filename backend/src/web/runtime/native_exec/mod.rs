//! Native in-process execution runtime backed by `codeberg-llm`, `codeberg-agent`, and `codeberg-mcp`.

pub(crate) mod executor;
pub(crate) mod messages;
pub(crate) mod messages_convert;
pub(crate) mod provider;
pub(crate) mod tasks;
pub(crate) mod tools;
pub(crate) mod tools_canvas_web;
pub(crate) mod tools_local;
pub(crate) mod tools_mcp;
pub(crate) mod usage;

pub(crate) use executor::NativeRunExecutor;
pub(crate) use tasks::{run_native_theme, NativeCodebaseStudyRunner};
