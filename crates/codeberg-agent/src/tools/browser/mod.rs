//! Native Rust Browser Use supervisor matching `agent/src/core/browser/`.

mod config;
mod error;
mod policy;
mod process;
mod process_io;
mod protocol;
mod registry;
mod sessions;
mod tools;
mod worker;

pub use config::{
    browser_enabled, browser_headless_enabled, browser_vision_enabled, worker_environment,
    BrowserConfig, BROWSER_USE_VERSION,
};
pub use error::BrowserError;
pub use protocol::{
    parse_worker_result, BrowserTaskOptions, BrowserTaskOutput, BrowserTaskStatus, BrowserUsage,
    BrowserUsageSink, WorkerResult,
};
pub use sessions::{BrowserSessionInfo, BrowserSupervisor};
pub use tools::{browser_tools, BrowserCloseTool, BrowserSessionsTool, BrowserTaskTool};
pub use worker::BROWSER_WORKER;
