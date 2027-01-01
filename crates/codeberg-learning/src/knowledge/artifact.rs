//! Canonical on-disk Knowledge artifact struct and note/identity helpers.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::knowledge::types::{
    KnowledgeCategory, KnowledgeClaim, KnowledgeConfidence, KnowledgeStatus, SourceRef,
    UserConfirmedNote,
};

/// Heading separating source-verified body text from provisional user-confirmed notes.
pub const USER_NOTES_HEADING: &str = "\n## User-confirmed notes (not source-verified)\n";

/// Canonical on-disk Knowledge artifact stored as Markdown with JSON frontmatter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeArtifact {
    pub id: String,
    pub title: String,
    pub category: KnowledgeCategory,

    #[serde(default)]
    pub slug: String,

    #[serde(default)]
    pub created_at: String,

    #[serde(default)]
    pub updated_at: String,

    #[serde(default)]
    pub last_verified_at: String,

    #[serde(default)]
    pub repositories: Vec<String>,

    #[serde(default)]
    pub source_interactions: Vec<String>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub historical_source_interactions: Vec<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revisions: Option<HashMap<String, String>>,

    #[serde(default, deserialize_with = "deserialize_source_commits")]
    pub source_commits: BTreeMap<String, String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_refs: Option<Vec<SourceRef>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hashes: Option<BTreeMap<String, String>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claims: Option<Vec<KnowledgeClaim>>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_ids: Vec<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_into: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_confirmed_notes: Option<Vec<UserConfirmedNote>>,

    pub confidence: KnowledgeConfidence,
    pub status: KnowledgeStatus,

    #[serde(default)]
    pub body: String,

    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Deserializes canonical `BTreeMap<String, String>` while tolerating legacy JSON arrays.
fn deserialize_source_commits<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct CommitsVisitor;

    impl<'de> Visitor<'de> for CommitsVisitor {
        type Value = BTreeMap<String, String>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("map of repo name to commit SHA, or legacy array")
        }

        fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();

            while let Some((key, value)) = map.next_entry::<String, Value>()? {
                if let Some(commit) = value.as_str() {
                    out.insert(key, commit.to_owned());
                }
            }

            Ok(out)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            while seq.next_element::<Value>()?.is_some() {}
            Ok(BTreeMap::new())
        }
    }

    deserializer.deserialize_any(CommitsVisitor)
}

/// Returns the source-verified body with provisional user-confirmed notes stripped.
pub fn without_user_notes(body: &str) -> String {
    body.split(USER_NOTES_HEADING)
        .next()
        .unwrap_or("")
        .trim()
        .to_owned()
}

/// Renders `body` followed by provisional user-confirmed notes when present.
pub fn with_user_notes(body: &str, notes: Option<&[UserConfirmedNote]>) -> String {
    let base = without_user_notes(body);

    let Some(notes) = notes.filter(|items| !items.is_empty()) else {
        return base;
    };

    let rendered = notes
        .iter()
        .map(|note| format!("- {} (user-confirmed, {})", note.text, note.confirmed_at))
        .collect::<Vec<_>>()
        .join("\n");

    format!("{base}\n{USER_NOTES_HEADING}{rendered}")
}

/// Returns a clone of `artifact` with `user_confirmed_notes` removed from metadata and body.
pub fn strip_user_notes(artifact: &KnowledgeArtifact) -> KnowledgeArtifact {
    let mut clean = artifact.clone();

    if clean
        .user_confirmed_notes
        .as_ref()
        .is_some_and(|notes| !notes.is_empty())
        || clean.body.contains(USER_NOTES_HEADING)
    {
        clean.user_confirmed_notes = None;
        clean.body = without_user_notes(&clean.body);
    }

    clean
}

/// Computes a deterministic 24-hex prefixed ID matching `agent/src/core/learning/store/identity.ts`.
pub fn stable_id(prefix: &str, parts: &[&str]) -> String {
    let digest = Sha256::digest(parts.join("\0").as_bytes());
    let hex_digest = hex::encode(digest);

    format!("{prefix}-{}", &hex_digest[..24])
}

/// Computes a key-order-independent SHA-256 fingerprint matching `dreaming/revision.ts`.
pub fn artifact_fingerprint(artifact: &KnowledgeArtifact) -> String {
    let mut normalized_artifact = artifact.clone();
    normalized_artifact.body = normalized_artifact.body.trim().to_owned();

    let raw = serde_json::to_value(normalized_artifact).unwrap_or(Value::Null);
    let canonical = canonicalize_json(raw);
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();

    hex::encode(Sha256::digest(&bytes))
}

fn canonicalize_json(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(canonicalize_json).collect()),
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map
                .into_iter()
                .filter(|(_, val)| !val.is_null())
                .map(|(key, val)| (key, canonicalize_json(val)))
                .collect();
            entries.sort_by(|(a, _), (b, _)| a.cmp(b));

            let mut out = Map::with_capacity(entries.len());

            for (key, val) in entries {
                out.insert(key, val);
            }

            Value::Object(out)
        }
        other => other,
    }
}
