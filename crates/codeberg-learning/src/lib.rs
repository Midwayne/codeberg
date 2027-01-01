//! Codebase Knowledge accumulation and Continuous Learning datasets, jobs, and evaluations.
//!
//! Knowledge (accumulating useful codebase findings to improve future answers) and
//! Learning (collecting reviewed data for post-training, evaluation, and RL) are
//! intentionally separated into distinct modules.

use thiserror::Error;

/// Knowledge domain: codebase study, findings, watches, and prompt retrieval.
pub mod knowledge {
    use serde::{Deserialize, Serialize};

    /// Scope for codebase knowledge retrieval and freshness tracking.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct KnowledgeScope {
        pub project_id: String,
    }
}

/// Learning domain: feedback, durable jobs, trajectory datasets, dreaming, and evaluations.
pub mod learning {
    use serde::{Deserialize, Serialize};

    /// Scope for continuous learning dataset and evaluation storage.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct LearningScope {
        pub project_id: String,
    }
}

/// Errors raised by Knowledge or Learning workflows.
#[derive(Debug, Error)]
pub enum LearningError {
    #[error("storage error: {0}")]
    Storage(String),

    #[error("invalid learning configuration: {0}")]
    Configuration(String),
}
