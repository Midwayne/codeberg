//! Scoped dynamic-context store, large tool-output spilling, and native context reader tools.

mod grep;
mod grep_walk;
mod limits;
mod path;
mod read;
mod safe_io;
mod skills;
mod spill;
mod store;
mod tail;
mod text_stream;
mod tools;

pub use grep::{grep_context, GrepInput};
pub use grep_walk::exceeds_regex_group_depth;
pub use limits::{
    clamp_int, content_hash, safe_cut_utf8, safe_segment, safe_start_utf8, MAX_CONTEXT_CHARS,
    MAX_FILE_BYTES, MAX_GREP_FILES, MAX_GREP_PATTERN, MAX_READ_LINES, MAX_REGEX_GROUP_DEPTH,
    MAX_SEGMENT_CHARS, MAX_TAIL_LINES, MAX_WALK_DEPTH, SPILL_CHARS, SPILL_HEAD_CHARS,
    SPILL_TAIL_CHARS,
};
pub use path::ContextError;
pub use read::{read_context, ReadInput};
pub use skills::{publish_skills, MAX_INLINE_SKILLS};
pub use spill::{
    is_spill_preview, is_terminal_tool, present_tool_output, record_terminal, spill_if_large,
    spill_preview, spill_result_count,
};
pub use store::ContextStore;
pub use tail::{tail_context, TailInput};
pub use tools::{context_tool_specs, ContextToolSpec};
