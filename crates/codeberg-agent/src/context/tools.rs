//! Tool descriptors and JSON schemas for `context_grep`, `context_tail`, and `context_read`.

use serde_json::{json, Value};

use super::limits::{MAX_GREP_PATTERN, MAX_REGEX_GROUP_DEPTH};

/// Metadata describing one native context tool ready for registration in the agent loop.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

/// Return the three native context reader tool specs matching `agent/src/core/context/tools.ts`.
pub fn context_tool_specs() -> Vec<ContextToolSpec> {
    vec![
        ContextToolSpec {
            name: "context_grep",
            description: "Search dynamic-context files (spilled tool output, history transcripts, MCP catalogs, terminal logs, skill files). Searches one line at a time and returns path:line:text. Use this to recover detail that was summarized or spilled out of the prompt.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_GREP_PATTERN,
                        "description": format!("Text or regular expression to find within one line (up to {MAX_GREP_PATTERN} characters). Regexes support up to {MAX_REGEX_GROUP_DEPTH} nested groups."),
                    },
                    "path": {
                        "type": "string",
                        "description": "File or directory. Relative paths are under the context root. Omit to search the whole context root.",
                    },
                    "literal": {
                        "type": "boolean",
                        "description": "Plain text when true (default). Regular expression when false.",
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Maximum matches (default 40, max 100).",
                    },
                },
                "required": ["pattern"],
            }),
        },
        ContextToolSpec {
            name: "context_tail",
            description: "Last lines of a dynamic-context file. Use on a spilled tool output or a terminal log before reading the whole file.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "File path (relative to the context root, or absolute and allowed).",
                    },
                    "lines": {
                        "type": "integer",
                        "description": "How many lines from the end (default 80, max 400).",
                    },
                },
                "required": ["path"],
            }),
        },
        ContextToolSpec {
            name: "context_read",
            description: "Read a dynamic-context file, or list a directory. Line numbers are 1-based. A directory listing shows one folder of MCP tools, skill files, or terminal logs together.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "start_line": { "type": "integer", "description": "First line to return (1-based)." },
                    "end_line": { "type": "integer", "description": "Last line to return, inclusive." },
                    "start_column": { "type": "integer", "description": "1-based character position in the first line; use the returned continuation position for long lines." },
                },
                "required": ["path"],
            }),
        },
    ]
}
