//! Journal entry wire encoding/decoding for `events.jsonl`.
use serde_json::{json, Map, Value};
use std::io;

#[derive(Debug, Clone, PartialEq)]
pub enum JournalEntry {
    Chunk(Value),
    Tool(Map<String, Value>),
}

impl JournalEntry {
    pub fn to_json_line(&self) -> io::Result<String> {
        let mut line = match self {
            Self::Chunk(chunk) => {
                if !chunk.is_object() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "chunk entry must be a JSON object",
                    ));
                }

                serde_json::to_string(&json!({ "kind": "chunk", "chunk": chunk }))?
            }
            Self::Tool(fields) => {
                let mut map = Map::with_capacity(fields.len() + 1);
                map.insert("kind".into(), Value::String("tool".into()));

                for (key, value) in fields {
                    if key != "kind" {
                        map.insert(key.clone(), value.clone());
                    }
                }

                serde_json::to_string(&Value::Object(map))?
            }
        };

        line.push('\n');

        Ok(line)
    }

    pub fn from_json_line(line: &str) -> io::Result<Self> {
        let mut map: Map<String, Value> = serde_json::from_str(line)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

        let Some(Value::String(kind)) = map.remove("kind") else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "missing journal kind",
            ));
        };

        match kind.as_str() {
            "chunk" => {
                let chunk = map.remove("chunk").ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "missing chunk payload")
                })?;

                if !chunk.is_object() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "chunk payload must be a JSON object",
                    ));
                }

                Ok(Self::Chunk(chunk))
            }
            "tool" => Ok(Self::Tool(map)),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unknown journal entry kind",
            )),
        }
    }
}
