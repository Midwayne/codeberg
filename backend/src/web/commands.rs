//! Immutable built-in completion metadata from the matching agent bundle.
use super::JSON_HEADERS;
use axum::body::Bytes;
use axum::response::{IntoResponse, Response};
use codeberg_d::settings_file::read;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::Path;

#[derive(Clone)]
pub(super) struct Commands(Bytes);

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Entry {
    trigger: String,
    title: String,
    summary: String,
    description: String,
    arg_hint: Option<String>,
}

impl Commands {
    pub(super) fn digest(value: OsString) -> crate::Result<String> {
        let digest = value
            .into_string()
            .map_err(|_| "invalid command catalog digest")?;
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err("invalid command catalog digest".into());
        }

        Ok(digest)
    }

    pub(super) fn load(directory: &Path, digest: &str) -> Option<Self> {
        let bytes = read(&directory.join("commands-v1.json")).ok()??;
        if format!("{:x}", Sha256::digest(&bytes)) != digest {
            return None;
        }

        let entries: Vec<Entry> = serde_json::from_slice(&bytes).ok()?;
        let mut seen = HashSet::new();
        if entries.is_empty()
            || !entries
                .iter()
                .all(|entry| entry.valid() && seen.insert(&entry.trigger))
        {
            return None;
        }

        Some(Self(Bytes::from(bytes)))
    }

    pub(super) fn response(&self) -> Response {
        (JSON_HEADERS, self.0.clone()).into_response()
    }
}

impl Entry {
    fn valid(&self) -> bool {
        self.trigger.starts_with('/')
            && self.trigger.len() > 1
            && !self.trigger.contains(char::is_whitespace)
            && !self.title.is_empty()
            && !self.summary.is_empty()
            && !self.description.is_empty()
            && self.arg_hint.as_ref().is_none_or(|hint| !hint.is_empty())
    }
}
