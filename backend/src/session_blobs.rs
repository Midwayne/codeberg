//! Restore references after page selection, relative to the opened JSON store.
use crate::session_files::{regular, subdirectory};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io;

const MISSING: &str = "[This content could not be found on disk.]";

pub(crate) fn restore(store: &File, id: &str, record: &mut Value) -> io::Result<()> {
    let mut texts = HashMap::new();
    visit(record, &mut |digest| {
        if let Some(text) = texts.get(digest) {
            return Ok(String::clone(text));
        }

        let text = match read(store, id, digest) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => MISSING.to_owned(),
            Err(error) => return Err(error),
        };

        texts.insert(digest.to_owned(), text.clone());
        Ok(text)
    })
}

fn read(store: &File, id: &str, digest: &str) -> io::Result<String> {
    let blobs = subdirectory(store, ".blobs")?;
    let chat = subdirectory(&blobs, id)?;
    let file = regular(&chat, &format!("{digest}.txt"))?;
    io::read_to_string(file)
}

fn reference(value: &Value) -> Option<&str> {
    let map = value.as_object()?;
    if map.len() != 1 {
        return None;
    }

    let digest = map.get("$codebergBlob")?.as_str()?;
    let valid = digest
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'));
    (digest.len() == 64 && valid).then_some(digest)
}

fn visit(
    value: &mut Value,
    resolve: &mut impl FnMut(&str) -> io::Result<String>,
) -> io::Result<()> {
    if let Some(digest) = reference(value) {
        *value = Value::String(resolve(digest)?);
        return Ok(());
    }

    match value {
        Value::Array(items) => items.iter_mut().try_for_each(|item| visit(item, resolve)),
        Value::Object(fields) => fields
            .values_mut()
            .try_for_each(|item| visit(item, resolve)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => Ok(()),
    }
}
