//! Native Rust Python `run_script` bridge matching `agent/src/core/script/`.

mod config;
mod describe;
mod file_sink;
mod mcp;
mod output;
mod prelude;
mod process;
mod protocol;
mod spawn;
mod tool;
mod tool_output;

pub(crate) use config::env_enabled;
pub use config::{script_timeout, ScriptConfig, MAX_SCRIPT_CALLS_IN_FLIGHT, SCRIPT_TOOL};
pub use describe::{script_tool_spec, SCRIPT_DESCRIPTION, SCRIPT_INSTRUCTIONS, SCRIPT_PURPOSE};
pub use file_sink::FileSink;
pub use mcp::{is_script_builtin_allowed, mcp_error_text, ScriptMcpProvider};
pub use output::{MemorySink, OutputSink, SinkResult};
pub use prelude::SCRIPT_PRELUDE;
pub use process::{run_python, PythonResult, PythonRun};
pub use protocol::{encode_reply, parse_request, ScriptDispatcher, ScriptReply, ScriptRequest};
pub use spawn::ScriptProcessError;
pub use tool::ScriptTool;
pub use tool_output::ScriptOutput;
