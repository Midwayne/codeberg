//! Worklist tool descriptors, JSON schemas, and async handlers matching `agent/src/core/worklist/tools.ts`.

use chrono::Utc;
use serde_json::{json, Value};

use super::entries::{add_entries, retire_entry};
use super::query::{query_worklist, MAX_PATTERN_CHARS};
use super::store::WorklistStore;
use super::types::{
    AddResult, NewEntry, ReadInput, ReadResult, RetireInput, RetireResult, WorklistError,
    MAX_ADD_ITEMS, MAX_ENTRY_CHARS, MAX_WORKLIST_ENTRIES,
};

/// Tool names exposed by the working list.
pub const WORKLIST_TOOL_NAMES: &[&str] = &["worklist_add", "worklist_read", "worklist_retire"];

/// System-prompt guidance appended whenever the working list tools are enabled.
pub const WORKLIST_INSTRUCTIONS: &str = "\n\nWorking list: this chat keeps a working list of facts that must not be lost, even when older history is summarized. Call worklist_add as soon as you confirm a finding (with its [path:start-end] citation), learn a constraint or decision the user gave, or settle a plan step; record each as one short, self-contained statement. Call worklist_read before answering a long or multi-step task, after earlier history was summarized, and when a scheduled or woken turn starts; pass pattern to grep it. When an entry proves wrong or stops applying, call worklist_retire with a correction instead of contradicting it silently. Entries are your notes, not evidence: re-read the code before citing a finding that may have changed.";

/// Metadata describing one worklist tool ready for registration in the agent loop.
#[derive(Debug, Clone, PartialEq)]
pub struct WorklistToolSpec {
    pub name: &'static str,
    pub description: String,
    pub input_schema: Value,
}

/// Handle `worklist_add` against `store`.
pub async fn handle_worklist_add(
    store: &WorklistStore,
    items: &[NewEntry],
    by: Option<&str>,
) -> Result<AddResult, WorklistError> {
    let now = Utc::now().to_rfc3339();
    store
        .update(|data| add_entries(data, items, by, &now))
        .await
}

/// Handle `worklist_read` against `store`.
pub async fn handle_worklist_read(
    store: &WorklistStore,
    input: &ReadInput,
) -> Result<ReadResult, WorklistError> {
    let data = store.read().await?;

    query_worklist(&data, input)
}

/// Handle `worklist_retire` against `store`.
pub async fn handle_worklist_retire(
    store: &WorklistStore,
    input: &RetireInput,
    by: Option<&str>,
) -> Result<RetireResult, WorklistError> {
    let now = Utc::now().to_rfc3339();
    store
        .update(|data| retire_entry(data, input, by, &now))
        .await
}

/// Return the three worklist tool definitions matching `agent/src/core/worklist/tools.ts`.
pub fn worklist_tool_specs() -> Vec<WorklistToolSpec> {
    vec![
        WorklistToolSpec {
            name: "worklist_add",
            description: format!(
                "Record findings, facts, user constraints, or decisions on this chat's working list so they survive history summaries. Up to {MAX_ADD_ITEMS} items per call, each under {MAX_ENTRY_CHARS} characters; optional tags group them (e.g. \"finding\", \"constraint\", \"todo\"). Text already on the list is not duplicated. Returns each entry's id."
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "items": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_ADD_ITEMS,
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string", "minLength": 1, "maxLength": MAX_ENTRY_CHARS },
                                "tags": { "type": "array", "items": { "type": "string" }, "maxItems": 8 },
                            },
                            "required": ["text"],
                            "additionalProperties": false,
                        },
                    },
                },
                "required": ["items"],
                "additionalProperties": false,
            }),
        },
        WorklistToolSpec {
            name: "worklist_read",
            description: "Read this chat's working list in the order entries were recorded. pattern greps entry text and tags (case-insensitive substring; regex: true for a regular expression); tag keeps one tag; include_retired also shows retired entries and their corrections.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "maxLength": MAX_PATTERN_CHARS },
                    "regex": { "type": "boolean" },
                    "tag": { "type": "string" },
                    "include_retired": { "type": "boolean" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_WORKLIST_ENTRIES },
                },
                "additionalProperties": false,
            }),
        },
        WorklistToolSpec {
            name: "worklist_retire",
            description: "Retire a working-list entry that turned out wrong or no longer applies. Give a short reason, and a correction to record the right statement as a new linked entry. Retired entries stay readable with include_retired.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "minLength": 1 },
                    "reason": { "type": "string" },
                    "correction": { "type": "string", "minLength": 1, "maxLength": MAX_ENTRY_CHARS },
                },
                "required": ["id"],
                "additionalProperties": false,
            }),
        },
    ]
}
