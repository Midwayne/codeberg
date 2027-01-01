//! Project catalog, persisted identities and lazily started project routers.

mod browser;
mod deletion;
mod discovery;
mod in_process;
mod mutations;
mod picker;
#[cfg(unix)]
mod queues;
mod routes;
mod startup;
mod target;

use crate::{
    api::{Error, Result},
    workspace::Repo,
    WorkerConfig,
};
pub use browser::ProjectRegistry;
#[cfg(unix)]
pub use queues::{discover_queues, QueueDiscovery};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub use startup::{catalog, startup, startup_with_registry};
use std::sync::atomic::{AtomicU64, Ordering};
pub(crate) use target::ProjectLease;
use target::Runtime;

use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, io, path::PathBuf, sync::Arc};

#[derive(Clone, Serialize, Deserialize)]
struct Project {
    id: String,
    name: String,
    roots: Vec<Repo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directory: Option<PathBuf>,
    #[serde(flatten)]
    extra: HashMap<String, Value>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    version: u32,
    default_id: String,
    legacy_id: String,
    projects: Vec<Project>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    removed: Vec<Value>,
    #[serde(flatten)]
    extra: HashMap<String, Value>,
}

const PROJECT_NOT_FOUND: Error = Error::new(404, "NOT_FOUND", "project not found");

fn project_id(identity: &str) -> String {
    let digest = Sha256::digest(identity.as_bytes());
    format!("p-{:.16}", format!("{digest:x}"))
}

struct Manager {
    home: PathBuf,
    generation: Arc<AtomicU64>,
    worker: Option<WorkerConfig>,
    data: Catalog,
    active: HashMap<String, Runtime>,
    startup_id: Option<String>,
}

impl Manager {
    // Retrying indexing or losing a root retires only the cached router.
    fn retire_router(&mut self, id: &str) {
        if let Some(runtime) = self.active.get_mut(id) {
            runtime.retire();
        }
    }

    fn project_dir(&self, id: &str) -> PathBuf {
        self.home.join("projects").join(id)
    }

    fn parsed_path(&self, id: &str) -> PathBuf {
        self.project_dir(id)
            .join("index")
            .join("codeberg.usearch.parsed")
    }

    fn save(&mut self, data: Catalog) -> Result<()> {
        fs::create_dir_all(&self.home)?;

        let file = tempfile::NamedTempFile::new_in(&self.home)?;
        serde_json::to_writer_pretty(&file, &data).map_err(io::Error::other)?;
        file.as_file().sync_all()?;
        file.persist(self.home.join("projects.json"))
            .map_err(|e| e.error)?;

        self.data = data;
        self.generation.fetch_add(1, Ordering::Release);

        Ok(())
    }

    fn view(&self) -> Value {
        let mut view = json!(self.data);
        view["vectorsEnabled"] = json!(self.worker.is_some());
        view
    }
}
