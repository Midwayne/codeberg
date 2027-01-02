//! `KnowledgeEngine` implementing `crate::traits::KnowledgeController`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::LearningError;
use crate::io::read_bytes_optional;
use crate::knowledge::dreaming::DreamingStore;
use crate::knowledge::dreaming_projection::DreamingDecision;
use crate::knowledge::freshness::{capture_repositories, current_verified_artifacts};
use crate::knowledge::portable::{
    ensure_portable_active, format_portable_pack, PortableFormat, PortableStore,
};
use crate::knowledge::portable_pack::select_sources;
use crate::knowledge::portable_types::{PortableMemoryPack, PortableNote};
use crate::knowledge::redact::redact_error;
use crate::knowledge::store::KnowledgeStore;
use crate::knowledge::study::{CodebaseStudyRunner, CodebaseStudyService};
use crate::learning::queue::DurableJobQueue;
use crate::learning::queue_types::{is_outage, JobKind, JobStatus};
use crate::settings::{read_settings, LearningSettings};
use crate::traits::{KnowledgeController, PortablePack};

#[derive(Debug, Deserialize)]
struct ProfileNotesFile {
    #[serde(default)]
    notes: Vec<PortableNote>,
}

/// Unified Knowledge subsystem engine decoupled from Learning datasets and HTTP routing.
pub struct KnowledgeEngine {
    root: PathBuf,
    project_roots: Vec<PathBuf>,
    store: KnowledgeStore,
    study: CodebaseStudyService,
    dreaming: DreamingStore,
    portable: PortableStore,
    has_model: bool,
    has_model_check: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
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
            has_model_check: None,
        }
    }

    /// Supplies a dynamic predicate reporting whether a learning model is currently configured.
    pub fn with_learning_model_check(mut self, check: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.study = self.study.with_learning_model_check(Arc::clone(&check));
        self.has_model_check = Some(check);
        self
    }

    /// Returns whether a learning model is currently configured.
    pub fn has_learning_model(&self) -> bool {
        self.has_model_check
            .as_ref()
            .map_or(self.has_model, |check| check())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn project_roots(&self) -> &[PathBuf] {
        &self.project_roots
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

    /// Cancels any active codebase study run immediately.
    pub fn cancel_study(&self) {
        self.study.cancel_study();
    }

    /// Assembles the current portable memory pack from projected fresh findings and profile notes.
    pub async fn assemble_portable_pack(&self) -> Result<PortableMemoryPack, LearningError> {
        let settings = read_settings(&self.root)?;
        ensure_portable_active(&settings)?;

        let all = self.store.list()?;
        let repos = capture_repositories(&self.project_roots).await;
        let fresh = current_verified_artifacts(&self.store, &all, &repos).await?;
        let sources = select_sources(&fresh, &settings);
        let notes = load_profile_notes(&self.root, &settings);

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
        let status = self.study.start_study_background().await?;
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
        let stalled = portable_stalled(&self.root, pack.pending);

        let mut payload = json!({
            "entries": pack.entries.len(),
            "notes": pack.notes.len(),
            "pending": pack.pending,
            "skipped": pack.skipped,
            "learning_model": self.has_learning_model(),
            "generated_at": pack.generated_at,
            "markdown_path": self.portable.markdown_path(),
            "json_path": self.portable.json_path(),
        });

        if let Some(stalled_info) = stalled {
            payload["stalled"] = stalled_info;
        }

        Ok(payload)
    }

    async fn export_portable(&self, format: &str) -> Result<PortablePack, LearningError> {
        let parsed_format = PortableFormat::parse(format)?;
        let pack = self.assemble_portable_pack().await?;

        format_portable_pack(&pack, parsed_format)
    }

    fn cancel_study(&self) {
        self.study.cancel_study();
    }
}

/// Loads user profile notes for portable packs when `profile && portable_notes` are enabled.
pub(crate) fn load_profile_notes(root: &Path, settings: &LearningSettings) -> Vec<PortableNote> {
    if !settings.profile || !settings.portable_notes {
        return Vec::new();
    }

    let Ok(Some(bytes)) = read_bytes_optional(root, Path::new("profile/notes.json")) else {
        return Vec::new();
    };

    serde_json::from_slice::<ProfileNotesFile>(&bytes)
        .map(|file| file.notes)
        .unwrap_or_default()
}

fn portable_stalled(root: &Path, pending: usize) -> Option<Value> {
    if pending == 0 {
        return None;
    }

    let queue = DurableJobQueue::new(root.to_path_buf());
    let failed = queue.list(JobStatus::Failed).ok()?;
    let job = failed
        .into_iter()
        .find(|job| job.kind == JobKind::RewritePortable)?;

    let error = job
        .last_error
        .as_deref()
        .map(redact_error)
        .unwrap_or_else(|| "portable rewrite failed".to_owned());

    Some(json!({
        "error": error,
        "outage": is_outage(job.last_error_category),
    }))
}
