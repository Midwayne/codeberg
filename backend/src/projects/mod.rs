//! Project catalog, persisted identities and lazily started project routers.
mod discovery;
mod mutations;
mod picker;
mod routes;
mod startup;

use crate::{api::Result, workspace::Repo, WorkerConfig};
use axum::Router;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub use startup::{catalog, startup};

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

type Runtime = Arc<tokio::sync::OnceCell<Router>>;
struct Manager {
    home: PathBuf,
    worker: Option<WorkerConfig>,
    data: Catalog,
    active: HashMap<String, Runtime>,
    startup_id: Option<String>,
}

impl Manager {
    fn parsed_path(&self, id: &str) -> PathBuf {
        self.home
            .join("projects")
            .join(id)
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
        Ok(())
    }

    fn view(&self) -> Value {
        let mut v = json!(self.data);
        v["vectorsEnabled"] = json!(self.worker.is_some());
        v
    }
}
