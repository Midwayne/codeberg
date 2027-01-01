//! Knowledge repository version, citation, claim, and provisional user note value types.

use serde::{Deserialize, Serialize};

/// Version snapshot of one repository root under a project directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryVersion {
    pub path: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

/// Repository-relative file citation attached to a Knowledge artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    pub repo: String,
    pub path: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

/// Verbatim quote backing a Knowledge claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeEvidence {
    pub repo: String,
    pub path: String,
    pub quote: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u64>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u64>,
}

/// Single codebase-specific claim paired with quoted source evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeClaim {
    pub statement: String,
    pub evidence: Vec<KnowledgeEvidence>,
}

/// Provisional user-confirmed note retained separately from source-verified facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserConfirmedNote {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub interaction_id: String,

    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_revision: String,

    pub text: String,
    pub confirmed_at: String,

    #[serde(default = "default_user_provenance")]
    pub provenance: String,
}

fn default_user_provenance() -> String {
    "user_confirmed".to_owned()
}
