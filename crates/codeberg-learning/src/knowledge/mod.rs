//! Knowledge domain: codebase study, findings, watches, dreaming, portable packs, and retrieval.

pub mod artifact;
pub mod artifact_io;
pub mod controller;
pub mod dreaming;
pub mod dreaming_io;
pub mod dreaming_ops;
pub mod dreaming_projection;
pub mod dreaming_types;
pub mod extract;
pub mod extract_builder;
pub mod extract_claims;
pub mod extract_json;
pub mod extract_prompt;
pub mod freshness;
pub mod freshness_source;
pub mod portable;
pub mod portable_format;
pub mod portable_markdown;
pub mod portable_pack;
pub mod portable_types;
pub mod redact;
pub mod redact_line;
pub mod retrieval;
pub mod retrieval_format;
pub mod store;
pub mod store_dedup;
pub mod store_ops;
pub mod study;
pub mod study_types;
pub mod types;
pub mod types_claims;
pub mod watch;

use serde::{Deserialize, Serialize};

pub use artifact::{
    artifact_fingerprint, stable_id, strip_user_notes, with_user_notes, without_user_notes,
    KnowledgeArtifact, USER_NOTES_HEADING,
};
pub use controller::KnowledgeEngine;
pub use dreaming::DreamingStore;
pub use dreaming_ops::is_daily_dreaming;
pub use dreaming_projection::{project_dreaming, summarize_report};
pub use dreaming_types::{
    DreamingChange, DreamingDecision, DreamingDecisionEntry, DreamingInputRef, DreamingReceipt,
    DreamingReport, DreamingStatus,
};
pub use extract::{ExtractionOutcome, KnowledgeExtractor};
pub use extract_claims::{render_knowledge_body, validate_claims};
pub use extract_json::parse_model_json;
pub use extract_prompt::{
    build_extraction_prompt, build_extraction_system, parse_extraction_response, ExtractionAction,
    ExtractionInput, ExtractionResponse, SourceObservation,
};
pub use freshness::{
    capture_repositories, capture_source_commits, check_commit_freshness,
    check_commit_freshness_sync, current_verified_artifacts, fresh_knowledge_artifacts,
    is_artifact_fresh, mark_stale_artifacts, observe_sources, projected_knowledge_artifacts,
    FreshnessCheck,
};
pub use portable::PortableStore;
pub use portable_format::{ensure_portable_active, format_portable_pack, PortableFormat};
pub use portable_markdown::render_portable_markdown;
pub use portable_pack::{
    assemble_pack, portable_fingerprint, procedure_entry, select_sources, source_info,
};
pub use portable_types::{
    PortableEntry, PortableExample, PortableField, PortableKind, PortableMemoryPack, PortableNote,
    PortableProvenance, PortableSourceInfo,
};
pub use redact::{redact_error, redact_json, redact_text};
pub use retrieval::{rank_knowledge, search_knowledge, KnowledgeSearchHit};
pub use retrieval_format::{format_knowledge_context, format_knowledge_index};
pub use store::{artifact_revision, KnowledgeStore};
pub use study::{CodebaseStudyService, CODEBASE_STUDY_TOKENS_ENV, DEFAULT_STUDY_TOKENS};
pub use study_types::{
    study_token_budget, CodebaseLearningsRecord, CodebaseStudyResult, CodebaseStudyRunner,
    CodebaseStudyState, CodebaseStudyStatus, LlmStudyRunner,
};
pub use types::{KnowledgeCategory, KnowledgeConfidence, KnowledgeStatus};
pub use types_claims::{
    KnowledgeClaim, KnowledgeEvidence, RepositoryVersion, SourceRef, UserConfirmedNote,
};
pub use watch::KnowledgeWatcher;

/// Scope for codebase knowledge retrieval and freshness tracking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeScope {
    pub project_id: String,
}
