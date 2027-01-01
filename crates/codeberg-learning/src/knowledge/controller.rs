//! `KnowledgeEngine` implementing `crate::traits::KnowledgeController`.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::error::LearningError;
use crate::knowledge::dreaming::DreamingStore;
use crate::knowledge::dreaming_projection::DreamingDecision;
use crate::knowledge::freshness::{capture_repositories, current_verified_artifacts};
use crate::knowledge::portable::{
    ensure_portable_active, format_portable_pack, PortableFormat, PortableStore,
};
use crate::knowledge::portable_pack::select_sources;
use crate::knowledge::portable_types::PortableNote;
use crate::knowledge::store::KnowledgeStore;
use crate::knowledge::study::{CodebaseStudyRunner, CodebaseStudyService};
use crate::settings::read_settings;
use crate::traits::{KnowledgeController, PortablePack};

/// Unified Knowledge subsystem engine decoupled from Learning datasets and HTTP routing.
pub struct KnowledgeEngine {
    root: PathBuf,
    project_roots: Vec<PathBuf>,
    store: KnowledgeStore,
    study: CodebaseStudyService,
    dreaming: DreamingStore,
    portable: PortableStore,
    has_model: bool,
}

impl KnowledgeEngine {
    pub fn new(
        root: impl Into<PathBuf>,
        project_roots: Vec<PathBuf>,
        study_runner: Option<Arc<dyn CodebaseStudyRunner>>,
    ) -> Self {
        let root_path = root.into();
        let has_model = study_runner.is_some();

        Self {
            store: KnowledgeStore::new(&root_path),
            study: CodebaseStudyService::new(&root_path, project_roots.clone(), study_runner),
            dreaming: DreamingStore::new(&root_path),
            portable: PortableStore::new(&root_path),
            root: root_path,
            project_roots,
            has_model,
        }
    }

    pub fn store(&self) -> &KnowledgeStore {
        &self.store
    }

    pub fn study(&self) -> &CodebaseStudyService {
        &self.study
    }

    pub fn dreaming(&self) -> &DreamingStore {
        &self.dreaming
    }

    pub fn portable(&self) -> &PortableStore {
        &self.portable
    }

    async fn assemble_portable_pack(
        &self,
    ) -> Result<crate::knowledge::portable_types::PortableMemoryPack, LearningError> {
        let settings = read_settings(&self.root)?;
        ensure_portable_active(&settings)?;

        let all = self.store.list()?;
        let repos = capture_repositories(&self.project_roots).await;
        let fresh = current_verified_artifacts(&self.store, &all, &repos).await?;
        let sources = select_sources(&fresh, &settings);
        let notes: Vec<PortableNote> = Vec::new();

        self.portable.assemble(&sources, &notes, &settings)
    }
}

#[async_trait]
impl KnowledgeController for KnowledgeEngine {
    async fn codebase_status(&self) -> Result<Value, LearningError> {
        let status = self.study.status().await?;
        serde_json::to_value(status).map_err(|err| LearningError::Storage(err.to_string()))
    }

    async fn trigger_codebase_study(&self) -> Result<Value, LearningError> {
        let status = self.study.run_study(CancellationToken::new()).await?;
        serde_json::to_value(status).map_err(|err| LearningError::Storage(err.to_string()))
    }

    async fn request_dreaming(&self) -> Result<Value, LearningError> {
        let settings = read_settings(&self.root)?;
        self.dreaming.enqueue_request(&settings)
    }

    async fn decide_dreaming(&self, report_id: &str, action: &str) -> Result<Value, LearningError> {
        let decision = DreamingDecision::parse(action)
            .ok_or_else(|| LearningError::InvalidInput("invalid dreaming action".into()))?;
        let settings = read_settings(&self.root)?;
        let repos = capture_repositories(&self.project_roots).await;
        let report = self
            .dreaming
            .decide(report_id, decision, &self.store, &repos, &settings)
            .await?;

        serde_json::to_value(report).map_err(|err| LearningError::Storage(err.to_string()))
    }

    async fn portable_status(&self) -> Result<Value, LearningError> {
        let pack = self.assemble_portable_pack().await?;

        Ok(json!({
            "entries": pack.entries.len(),
            "notes": pack.notes.len(),
            "pending": pack.pending,
            "skipped": pack.skipped,
            "learning_model": self.has_model,
            "generated_at": pack.generated_at,
            "markdown_path": self.portable.markdown_path(),
            "json_path": self.portable.json_path(),
        }))
    }

    async fn export_portable(&self, format: &str) -> Result<PortablePack, LearningError> {
        let parsed_format = PortableFormat::parse(format)?;
        let pack = self.assemble_portable_pack().await?;

        format_portable_pack(&pack, parsed_format)
    }
}
