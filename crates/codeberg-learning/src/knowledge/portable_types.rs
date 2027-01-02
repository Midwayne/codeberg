//! Portable memory pack schema types matching `agent/src/core/learning/portable/types.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::knowledge::types::{KnowledgeCategory, KnowledgeConfidence};

/// Entry category inside a portable memory pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortableKind {
    Concept,
    Data,
    Api,
    Procedure,
    Rule,
}

impl PortableKind {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Data, "Data"),
        (Self::Api, "APIs"),
        (Self::Procedure, "Procedures"),
        (Self::Rule, "Rules"),
        (Self::Concept, "Concepts"),
    ];
}

/// Truth origin of a portable entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortableProvenance {
    SourceVerified,
    UserConfirmed,
}

/// Named table column, API parameter, response field, or enum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortableField {
    pub name: String,
    pub meaning: String,
}

/// Example request, query, or command template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortableExample {
    pub description: String,
    pub text: String,
}

/// Provenance metadata tying a portable entry back to its source artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortableSourceInfo {
    pub artifact_id: String,
    pub category: KnowledgeCategory,
    pub confidence: KnowledgeConfidence,
    pub provenance: PortableProvenance,
    pub fingerprint: String,
    pub updated_at: String,
}

/// Rewritten finding entry inside a portable memory pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortableEntry {
    pub schema_version: u32,
    pub kind: PortableKind,
    pub title: String,
    pub summary: String,
    pub facts: Vec<String>,
    pub fields: Vec<PortableField>,
    pub steps: Vec<String>,
    pub examples: Vec<PortableExample>,
    pub caveats: Vec<String>,
    pub source: PortableSourceInfo,
    pub written_at: String,
}

/// User preference note optionally included when `portableNotes` is enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortableNote {
    pub kind: String,
    pub statement: String,
    pub updated_at: String,
}

/// Complete portable memory pack matching `agent/src/core/learning/portable/types.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortableMemoryPack {
    pub schema_version: u32,
    pub record_type: String,
    pub generated_at: String,
    pub repositories: BTreeMap<String, String>,
    pub entries: Vec<PortableEntry>,
    pub notes: Vec<PortableNote>,
    pub pending: usize,
    pub skipped: usize,
}
