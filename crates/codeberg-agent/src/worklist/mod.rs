//! Per-chat structured working list persisting findings across history compaction.

mod entries;
mod query;
mod store;
mod tools;
mod types;

pub use entries::{add_entries, retire_entry};
pub use query::{query_worklist, DEFAULT_READ_LIMIT, MAX_PATTERN_CHARS};
pub use store::{is_valid_session_id, WorklistStore};
pub use tools::{
    handle_worklist_add, handle_worklist_read, handle_worklist_retire, worklist_tool_specs,
    WorklistToolSpec, WORKLIST_INSTRUCTIONS, WORKLIST_TOOL_NAMES,
};
pub use types::{
    empty_worklist, AddResult, DuplicateEntry, NewEntry, ReadInput, ReadResult, RetireInput,
    RetireResult, RetiredInfo, WorklistData, WorklistEntry, WorklistError, MAX_ADD_ITEMS,
    MAX_ENTRY_CHARS, MAX_WORKLIST_ENTRIES,
};
