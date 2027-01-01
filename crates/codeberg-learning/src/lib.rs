//! Codebase Knowledge accumulation and Continuous Learning datasets, jobs, and evaluations.
//!
//! Knowledge (accumulating useful codebase findings to improve future answers) and
//! Learning (collecting reviewed data for post-training, evaluation, and RL) share
//! settings and storage utilities but remain strictly separated into distinct modules.

pub mod error;
pub mod io;
pub mod settings;
pub mod traits;

pub use error::LearningError;
pub use settings::{
    apply_settings_patch, read_settings, write_settings, DatasetKindsSettings,
    KnowledgeCategoriesSettings, LearningSettings, KNOWLEDGE_CATEGORIES,
};
pub use traits::{KnowledgeController, PortablePack};

/// Knowledge domain: codebase study, findings, watches, dreaming, portable packs, and retrieval.
pub mod knowledge {
    use serde::{Deserialize, Serialize};

    /// Scope for codebase knowledge retrieval and freshness tracking.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct KnowledgeScope {
        pub project_id: String,
    }
}

/// Learning domain: feedback, durable jobs, trajectory datasets, review, and evaluations.
pub mod learning {
    use serde::{Deserialize, Serialize};

    /// Scope for continuous learning dataset and evaluation storage.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct LearningScope {
        pub project_id: String,
    }
}
