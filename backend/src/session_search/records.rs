//! Ordered search of one saved conversation at a time.
use super::Query;
use crate::session_files::{json_directory, regular, sqlite_database, valid_id};
use crate::{message_payloads, session_blobs, session_queries::decode_messages, sidebar};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    PinnedChats,
}

#[derive(Deserialize)]
struct Chat {
    id: String,
    messages: Vec<Value>,
}

pub fn json_search(dir: &Path, raw: &str, scope: Scope) -> Result<Vec<Value>> {
    let query = Query::new(raw);
    if scope == Scope::All && query.is_none() {
        return Ok(Vec::new());
    }

    let store = json_directory(dir)?;
    let summaries = sidebar::json_rows(dir)?;
    search(scope, query.as_ref(), summaries, |id| load(&store, id))
}

pub fn sqlite_search(dir: &Path, raw: &str, scope: Scope) -> Result<Vec<Value>> {
    let query = Query::new(raw);
    if scope == Scope::All && query.is_none() {
        return Ok(Vec::new());
    }

    let mut db = sqlite_database(dir)?;
    let tx = db.transaction()?;
    let needle = query.as_ref().map_or("", |query| query.needle.as_str());
    let candidates = sidebar::selected_rows(&tx, needle)?;

    // Keep the same view of titles, indexed text and original messages.
    let hits = search(scope, query.as_ref(), candidates, |id| {
        let payloads = message_payloads(&tx, id, 0, -1)?;
        Ok(decode_messages(payloads)?)
    })?;
    tx.commit()?;

    Ok(hits)
}

fn load(store: &File, id: &str) -> Result<Vec<Value>> {
    let file = regular(store, &format!("{id}.json"))?;
    let mut chat: Chat = serde_json::from_reader(BufReader::new(file))?;
    if chat.id != id {
        return Err("chat changed during search".into());
    }

    // Never restore tool outputs, file URLs or reasoning while searching.
    for message in &mut chat.messages {
        if !matches!(message["role"].as_str(), Some("user" | "assistant")) {
            continue;
        }
        if let Some(parts) = message["parts"].as_array_mut() {
            for part in parts.iter_mut().filter(|part| part["type"] == "text") {
                if let Some(text) = part.get_mut("text") {
                    session_blobs::restore(store, id, text)?;
                }
            }
        }
    }

    Ok(chat.messages)
}

fn search(
    scope: Scope,
    query: Option<&Query>,
    summaries: Value,
    mut messages: impl FnMut(&str) -> Result<Vec<Value>>,
) -> Result<Vec<Value>> {
    let mut hits = Vec::new();
    for summary in summaries.as_array().ok_or("expected sidebar rows")? {
        if scope == Scope::PinnedChats && summary["pinned"] != true {
            continue;
        }

        let id = summary["id"]
            .as_str()
            .filter(|id| valid_id(id))
            .ok_or("invalid chat id")?;
        let title = summary["title"].as_str().ok_or("missing chat title")?;
        if query.is_none_or(|query| title.to_lowercase().contains(&query.needle)) {
            hits.push(merge(summary, json!({"role":"title","snippet":title}))?);
        }

        // Blank pinned-chat searches list all titles without opening payloads.
        let Some(query) = query else {
            continue;
        };
        let chat = messages(id)?;

        // The agent checks the limit after the first message hit and at
        // chat boundaries. A title at position 100 can yield 101 hits.
        for (index, message) in chat.iter().enumerate() {
            if let Some(hit) = query.message(message, index)? {
                hits.push(merge(summary, hit)?);
                if hits.len() >= LIMIT {
                    return Ok(hits);
                }
            }
        }

        if hits.len() >= LIMIT {
            break;
        }
    }

    Ok(hits)
}

fn merge(summary: &Value, mut hit: Value) -> Result<Value> {
    let row = summary.as_object().ok_or("expected sidebar row")?;
    hit.as_object_mut()
        .ok_or("expected search hit")?
        .extend(row.clone());
    Ok(hit)
}
