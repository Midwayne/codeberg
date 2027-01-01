//! Canonical Knowledge enums and re-exports.

use std::fmt;

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize};

use crate::settings::KnowledgeCategoriesSettings;

pub use crate::knowledge::artifact::{
    artifact_fingerprint, stable_id, strip_user_notes, with_user_notes, without_user_notes,
    KnowledgeArtifact, USER_NOTES_HEADING,
};
pub use crate::knowledge::types_claims::{
    KnowledgeClaim, KnowledgeEvidence, RepositoryVersion, SourceRef, UserConfirmedNote,
};

/// Knowledge artifact category directory names matching `KNOWLEDGE_CATEGORIES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KnowledgeCategory {
    Services,
    Flows,
    Concepts,
    Debugging,
    Procedures,
}

impl KnowledgeCategory {
    pub const ALL: [Self; 5] = [
        Self::Services,
        Self::Flows,
        Self::Concepts,
        Self::Debugging,
        Self::Procedures,
    ];

    pub const SOURCE: [Self; 4] = [Self::Services, Self::Flows, Self::Concepts, Self::Debugging];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Services => "services",
            Self::Flows => "flows",
            Self::Concepts => "concepts",
            Self::Debugging => "debugging",
            Self::Procedures => "procedures",
        }
    }

    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw {
            "services" => Some(Self::Services),
            "flows" => Some(Self::Flows),
            "concepts" => Some(Self::Concepts),
            "debugging" => Some(Self::Debugging),
            "procedures" => Some(Self::Procedures),
            _ => None,
        }
    }

    pub fn is_source_category(self) -> bool {
        !matches!(self, Self::Procedures)
    }

    pub fn is_enabled(self, settings: &KnowledgeCategoriesSettings) -> bool {
        match self {
            Self::Services => settings.services,
            Self::Flows => settings.flows,
            Self::Concepts => settings.concepts,
            Self::Debugging => settings.debugging,
            Self::Procedures => settings.procedures,
        }
    }
}

/// Confidence level serialized canonically as `"low" | "medium" | "high"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum KnowledgeConfidence {
    Low,
    Medium,
    High,
}

impl KnowledgeConfidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn from_score(score: f64) -> Self {
        if score < 0.4 {
            Self::Low
        } else if score < 0.75 {
            Self::Medium
        } else {
            Self::High
        }
    }
}

impl<'de> Deserialize<'de> for KnowledgeConfidence {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ConfidenceVisitor;

        impl Visitor<'_> for ConfidenceVisitor {
            type Value = KnowledgeConfidence;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("confidence string (low|medium|high) or legacy float")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                match value {
                    "low" => Ok(KnowledgeConfidence::Low),
                    "medium" => Ok(KnowledgeConfidence::Medium),
                    "high" => Ok(KnowledgeConfidence::High),
                    other => Err(E::custom(format!("invalid confidence value: {other}"))),
                }
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
                Ok(KnowledgeConfidence::from_score(value))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(KnowledgeConfidence::from_score(value as f64))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(KnowledgeConfidence::from_score(value as f64))
            }
        }

        deserializer.deserialize_any(ConfidenceVisitor)
    }
}

/// Lifecycle status of a Knowledge artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeStatus {
    Active,
    NeedsVerification,
    Archived,
}

impl KnowledgeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::NeedsVerification => "needs_verification",
            Self::Archived => "archived",
        }
    }
}
