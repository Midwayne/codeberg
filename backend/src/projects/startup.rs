use super::discovery::discover;
use super::{project_id, routes::route, Catalog, Manager, Project};
use crate::api::build_router;
use crate::workspace::{parse_roots, Repo};
use crate::WorkerConfig;
use axum::Router;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::{fs, io};
use tokio::sync::OnceCell;

pub fn catalog(home: &Path, worker: Option<WorkerConfig>) -> io::Result<Router> {
    startup(home, "", worker)
}

pub fn startup(home: &Path, config: &str, worker: Option<WorkerConfig>) -> io::Result<Router> {
    let mut manager = Manager {
        home: home.into(),
        data: Catalog::load(home)?,
        worker,
        active: HashMap::new(),
        startup_id: None,
    };

    let roots = parse_roots(config)?;
    if !roots.is_empty() {
        manager.start_configured(config, roots)?;
    }

    Ok(Router::new()
        .fallback(route)
        .with_state(Arc::new(Mutex::new(manager))))
}

fn valid_id(id: &str) -> bool {
    id.len() == 18
        && id
            .strip_prefix("p-")
            .is_some_and(|suffix| suffix.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

impl Catalog {
    fn load(home: &Path) -> io::Result<Self> {
        let mut catalog: Self = match fs::read(home.join("projects.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self {
                version: 1,
                projects: Vec::new(),
                removed: Vec::new(),
                default_id: String::new(),
                legacy_id: String::new(),
                extra: HashMap::new(),
            },
            Err(error) => return Err(error),
        };

        catalog.validate()?;

        for project in &mut catalog.projects {
            if let Some(dir) = project.directory.as_deref().filter(|dir| dir.is_dir()) {
                project.roots = discover(dir);
            }
        }

        Ok(catalog)
    }

    fn validate(&self) -> io::Result<()> {
        if self.version != 1 || (!self.legacy_id.is_empty() && !valid_id(&self.legacy_id)) {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let mut ids = HashSet::new();

        for project in &self.projects {
            if project.roots.is_empty() || !valid_id(&project.id) || !ids.insert(&project.id) {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }

        let valid_default = if ids.is_empty() {
            self.default_id.is_empty()
        } else {
            ids.contains(&self.default_id)
        };

        if !valid_default {
            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok(())
    }
}

impl Manager {
    fn start_configured(&mut self, config: &str, roots: Vec<Repo>) -> io::Result<()> {
        let identity = roots
            .iter()
            .map(|repo| repo.root.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\0");
        let id = project_id(&identity);

        // Explicit deletion takes precedence over inherited startup settings.
        if self.data.removed.iter().any(|entry| entry["id"] == id) {
            return Ok(());
        }

        let mut data = self.data.clone();

        if !data.projects.iter().any(|project| project.id == id) {
            if data.legacy_id.is_empty() {
                data.legacy_id = id.clone();
            }

            data.projects.push(Project::configured(id.clone(), roots));
        }

        data.default_id = id.clone();
        self.startup_id = Some(id.clone());

        let router = build_router(config, self.worker.clone(), Some(self.parsed_path(&id)))?;
        self.active
            .insert(id, Arc::new(OnceCell::new_with(Some(router))));

        self.save(data)
            .map_err(|_| io::Error::other("could not persist startup project"))
    }
}

impl Project {
    fn configured(id: String, roots: Vec<Repo>) -> Self {
        let name = match roots.as_slice() {
            [repo] => repo
                .root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            _ => "Existing workspace".into(),
        };

        Self {
            id,
            name,
            roots,
            directory: None,
            extra: HashMap::new(),
        }
    }
}
