//! Compare selected chat pages without writing metadata.
use crate::session_files::{json_directory, regular, sqlite_database};
use crate::{message_payloads, session_blobs};
use serde::de::{DeserializeSeed, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::{Map, Value};
use std::fmt;
use std::io::BufReader;
use std::path::Path;

#[derive(Clone, Copy)]
struct Page {
    offset: u64,
    limit: usize,
}

impl Page {
    fn new(id: &str, offset: u64, limit: usize) -> Result<Self, &'static str> {
        let valid = id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
        if !valid || !(1..=64).contains(&id.len()) || limit == 0 {
            return Err("invalid session id or page size");
        }

        Ok(Self {
            offset,
            limit: limit.min(400),
        })
    }
}

/// JSON requires scanning the complete record, including metadata after messages.
pub fn json_page(
    dir: &Path,
    id: &str,
    offset: u64,
    limit: usize,
) -> Result<Value, Box<dyn std::error::Error>> {
    let page = Page::new(id, offset, limit)?;
    let store = json_directory(dir)?;
    let file = regular(&store, &format!("{id}.json"))?;
    let mut input = serde_json::Deserializer::from_reader(BufReader::new(file));

    let mut record = input.deserialize_map(Record(page))?;
    input.end()?;
    if record["id"] != id {
        return Err("chat id does not match file".into());
    }

    session_blobs::restore(&store, id, &mut record)?;
    Ok(record)
}

struct Record(Page);

impl<'de> Visitor<'de> for Record {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a saved chat")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Value, A::Error> {
        let mut record = Map::new();

        while let Some(key) = fields.next_key::<String>()? {
            if record.contains_key(&key) {
                return Err(A::Error::custom("duplicate session field"));
            }

            let value = if key == "messages" {
                fields.next_value_seed(self.0)?
            } else {
                fields.next_value()?
            };
            record.insert(key, value);
        }

        if !record.contains_key("messages") {
            return Err(A::Error::missing_field("messages"));
        }

        Ok(Value::Object(record))
    }
}

impl<'de> DeserializeSeed<'de> for Page {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, data: D) -> Result<Value, D::Error> {
        data.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Page {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an array of chat messages")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut messages: A) -> Result<Value, A::Error> {
        let mut selected = Vec::new();
        for _ in 0..self.offset {
            if messages.next_element::<IgnoredAny>()?.is_none() {
                return Ok(Value::Array(selected));
            }
        }

        while selected.len() < self.limit {
            let Some(message) = messages.next_element()? else {
                return Ok(Value::Array(selected));
            };
            selected.push(message);
        }

        while messages.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Value::Array(selected))
    }
}

/// Match the worker's stored page, removing the internal sidebar turn count.
pub fn sqlite_page(
    dir: &Path,
    id: &str,
    offset: u64,
    limit: usize,
) -> Result<Value, Box<dyn std::error::Error>> {
    let page = Page::new(id, offset, limit)?;
    let mut db = sqlite_database(dir)?;
    let tx = db.transaction()?;
    let meta: String = tx.query_row("SELECT meta FROM chats WHERE id=?", [id], |row| row.get(0))?;

    let mut record: Map<String, Value> = serde_json::from_str(&meta)?;
    if record.get("id").and_then(Value::as_str) != Some(id) {
        return Err("chat id does not match database row".into());
    }
    record.remove("turns");

    let payloads = message_payloads(&tx, id, page.offset.try_into()?, page.limit.try_into()?)?;
    tx.commit()?;

    let messages = payloads
        .into_iter()
        .map(|raw| serde_json::from_str(&raw))
        .collect::<serde_json::Result<Vec<Value>>>()?;
    record.insert("messages".to_owned(), Value::Array(messages));

    Ok(Value::Object(record))
}
