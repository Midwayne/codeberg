//! Streaming UIMessage state machine folding text, reasoning, media, metadata, and data chunks.
use super::reconstruct_tool_parts::{current_step_start, merge_objects, PartialToolCall};
use super::reconstruct_tools::handle_tool_chunk;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct StreamState {
    pub id: String,
    metadata: Option<Value>,
    parts: Vec<Value>,
    active_text: HashMap<String, usize>,
    active_reasoning: HashMap<String, usize>,
    partial_tools: HashMap<String, PartialToolCall>,
}

impl StreamState {
    pub(crate) fn snapshot(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("id".into(), Value::String(self.id.clone()));
        obj.insert("role".into(), Value::String("assistant".into()));
        obj.insert("parts".into(), Value::Array(self.parts.clone()));

        if let Some(meta) = &self.metadata {
            obj.insert("metadata".into(), meta.clone());
        }

        Value::Object(obj)
    }

    pub(crate) fn apply_chunk(
        &mut self,
        kind: &str,
        chunk: &Map<String, Value>,
    ) -> Result<bool, ()> {
        if handle_tool_chunk(kind, chunk, &mut self.parts, &mut self.partial_tools)? {
            return Ok(true);
        }

        match kind {
            "start" => Ok(self.apply_start(chunk)),
            "start-step" => {
                self.parts.push(json!({ "type": "step-start" }));
                Ok(false)
            }
            "finish-step" | "error" | "abort" => Ok(false),
            "reset-step" => Ok(self.apply_reset_step()),
            "finish" | "message-metadata" => Ok(self.merge_metadata(chunk.get("messageMetadata"))),
            "text-start" => self.start_stream_part(chunk, "text", false),
            "text-delta" => self.delta_stream_part(chunk, false),
            "text-end" => self.end_stream_part(chunk, false),
            "reasoning-start" => self.start_stream_part(chunk, "reasoning", true),
            "reasoning-delta" => self.delta_stream_part(chunk, true),
            "reasoning-end" => self.end_stream_part(chunk, true),
            "file" | "reasoning-file" => {
                self.push_copied(kind, chunk, &["mediaType", "url", "providerMetadata"]);
                Ok(true)
            }
            "source-url" => {
                self.push_copied(
                    "source-url",
                    chunk,
                    &["sourceId", "url", "title", "providerMetadata"],
                );
                Ok(true)
            }
            "source-document" => {
                self.push_copied(
                    "source-document",
                    chunk,
                    &[
                        "sourceId",
                        "mediaType",
                        "title",
                        "filename",
                        "providerMetadata",
                    ],
                );
                Ok(true)
            }
            "custom" => {
                self.push_copied("custom", chunk, &["kind", "providerMetadata"]);
                Ok(true)
            }
            "steering-message" => {
                self.push_copied("steering-message", chunk, &["id", "parts"]);
                Ok(true)
            }
            other if other.starts_with("data-") => Ok(self.apply_data(other, chunk)),
            _ => Ok(false),
        }
    }

    fn apply_start(&mut self, chunk: &Map<String, Value>) -> bool {
        let incoming_id = chunk.get("messageId").and_then(Value::as_str);
        let should_reset = incoming_id.is_some_and(|id| id != self.id);

        if should_reset {
            self.id = incoming_id.unwrap_or_default().to_owned();
            self.metadata = None;
            self.parts.clear();
            self.active_text.clear();
            self.active_reasoning.clear();
            self.partial_tools.clear();
        } else if let Some(id) = incoming_id {
            self.id = id.to_owned();
        }

        let meta_changed = self.merge_metadata(chunk.get("messageMetadata"));
        should_reset || incoming_id.is_some() || meta_changed
    }

    fn apply_reset_step(&mut self) -> bool {
        let start = current_step_start(&self.parts);
        self.active_text.clear();
        self.active_reasoning.clear();
        self.partial_tools.clear();

        if start < self.parts.len() {
            self.parts.truncate(start);
            return true;
        }

        false
    }

    fn apply_data(&mut self, kind: &str, chunk: &Map<String, Value>) -> bool {
        if chunk.get("transient").and_then(Value::as_bool) == Some(true) {
            return false;
        }

        if let Some(id) = chunk.get("id").and_then(Value::as_str) {
            if let Some(existing) = self.parts.iter_mut().find(|part| {
                part.get("type").and_then(Value::as_str) == Some(kind)
                    && part.get("id").and_then(Value::as_str) == Some(id)
            }) {
                if let (Some(obj), Some(data)) = (existing.as_object_mut(), chunk.get("data")) {
                    obj.insert("data".into(), data.clone());
                }
                return true;
            }
        }

        self.parts.push(Value::Object(chunk.clone()));
        true
    }

    fn merge_metadata(&mut self, incoming: Option<&Value>) -> bool {
        let Some(meta) = incoming.filter(|val| !val.is_null()) else {
            return false;
        };

        self.metadata = Some(match &self.metadata {
            Some(existing) => merge_objects(existing, meta),
            None => meta.clone(),
        });

        true
    }

    fn push_copied(&mut self, kind: &str, chunk: &Map<String, Value>, fields: &[&str]) {
        let mut part = Map::new();
        part.insert("type".into(), Value::String(kind.into()));

        for field in fields {
            copy_field(chunk, &mut part, field);
        }

        self.parts.push(Value::Object(part));
    }

    fn start_stream_part(
        &mut self,
        chunk: &Map<String, Value>,
        kind: &str,
        reasoning: bool,
    ) -> Result<bool, ()> {
        let id = chunk
            .get("id")
            .and_then(Value::as_str)
            .ok_or(())?
            .to_owned();
        let mut part = Map::new();
        part.insert("type".into(), Value::String(kind.into()));

        if reasoning {
            part.insert("id".into(), Value::String(id.clone()));
        }

        part.insert("text".into(), Value::String(String::new()));
        copy_field(chunk, &mut part, "providerMetadata");
        part.insert("state".into(), Value::String("streaming".into()));

        let index = self.parts.len();
        self.parts.push(Value::Object(part));

        if reasoning {
            self.active_reasoning.insert(id, index);
        } else {
            self.active_text.insert(id, index);
        }

        Ok(true)
    }

    fn delta_stream_part(
        &mut self,
        chunk: &Map<String, Value>,
        reasoning: bool,
    ) -> Result<bool, ()> {
        let id = chunk.get("id").and_then(Value::as_str).ok_or(())?;
        let index = if reasoning {
            *self.active_reasoning.get(id).ok_or(())?
        } else {
            *self.active_text.get(id).ok_or(())?
        };

        let delta = chunk
            .get("delta")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let part = self.parts[index].as_object_mut().ok_or(())?;

        if let Some(Value::String(text)) = part.get_mut("text") {
            text.push_str(delta);
        }

        copy_field(chunk, part, "providerMetadata");
        Ok(true)
    }

    fn end_stream_part(&mut self, chunk: &Map<String, Value>, reasoning: bool) -> Result<bool, ()> {
        let id = chunk.get("id").and_then(Value::as_str).ok_or(())?;
        let index = if reasoning {
            self.active_reasoning.remove(id).ok_or(())?
        } else {
            self.active_text.remove(id).ok_or(())?
        };

        let part = self.parts[index].as_object_mut().ok_or(())?;
        part.insert("state".into(), Value::String("done".into()));

        if !reasoning {
            copy_field(chunk, part, "citations");
        }

        copy_field(chunk, part, "providerMetadata");
        Ok(true)
    }
}

fn copy_field(src: &Map<String, Value>, dst: &mut Map<String, Value>, key: &str) {
    if let Some(val) = src.get(key).filter(|val| !val.is_null()) {
        dst.insert(key.into(), val.clone());
    }
}
