use super::discovery::discover;
use super::{project_id, Catalog, Manager, Project, ProjectRegistry, Runtime};
use crate::api::{build_backend, router_from_backend};
use crate::workspace::{parse_roots, Repo};
use crate::WorkerConfig;
use axum::Router;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::{fs, io};

pub fn catalog(home: &Path, worker: Option<WorkerConfig>) -> io::Result<Router> {
    startup(home, "", worker)
}

pub fn startup(home: &Path, config: &str, worker: Option<WorkerConfig>) -> io::Result<Router> {
    startup_with_registry(home, config, worker).map(|(router, _)| router)
}

pub fn startup_with_registry(
    home: &Path,
    config: &str,
    worker: Option<WorkerConfig>,
) -> io::Result<(Router, ProjectRegistry)> {
    let mut manager = Manager {
        generation: Arc::default(),
        home: home.into(),
        data: Catalog::load(home)?,
        worker,
        active: HashMap::new(),
        startup_id: None,
    };

    let roots = parse_roots(config)?;
    if roots.is_empty() && !config.trim().is_empty() {
        return Err(io::Error::other("none of the configured roots exist"));
    }

    let configured = (!roots.is_empty()).then(|| configured_id(&roots));
    manager.data.rediscover(configured.as_deref());

    if let Some(id) = configured {
        manager.start_configured(config, id, roots)?;
    }

    Ok(ProjectRegistry::attach(manager))
}

fn configured_id(roots: &[Repo]) -> String {
    let identity = roots
        .iter()
        .map(|repo| repo.root.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\0");

    project_id(&identity)
}

fn valid_id(id: &str) -> bool {
    id.len() == 18
        && id
            .strip_prefix("p-")
            .is_some_and(|suffix| suffix.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

impl Catalog {
    fn load(home: &Path) -> io::Result<Self> {
        let catalog: Self = match fs::read(home.join("projects.json")) {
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
        Ok(catalog)
    }

    /// Launch-configured projects keep exactly the roots and keys they were given.
    fn rediscover(&mut self, configured: Option<&str>) {
        let legacy = self.legacy_id.clone();

        for project in &mut self.projects {
            if project.id != legacy && Some(project.id.as_str()) != configured {
                project.rediscover();
            }
        }
    }

    pub(super) fn validate(&self) -> io::Result<()> {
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
    fn start_configured(&mut self, config: &str, id: String, roots: Vec<Repo>) -> io::Result<()> {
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

        let backend = build_backend(config, self.worker.clone(), Some(self.parsed_path(&id)))?;
        let router = router_from_backend(Arc::clone(&backend));
        self.active
            .insert(id, Runtime::initialized(router, backend));

        self.save(data)
            .map_err(|_| io::Error::other("could not persist startup project"))
    }
}

impl Project {
    /// Pick up repositories cloned or removed while Codeberg was stopped. A
    /// project added before discovery existed has one root and no directory;
    /// it is split now. The ID never changes, so chats and knowledge stay.
    fn rediscover(&mut self) {
        let dir = match (&self.directory, self.roots.as_slice()) {
            (Some(dir), _) => dir.clone(),
            (None, [only]) => only.root.clone(),
            _ => return,
        };

        // An unmounted drive or missing folder keeps the roots it had.
        if dir.read_dir().is_err() {
            return;
        }

        let key = self
            .roots
            .first()
            .filter(|repo| repo.root == dir)
            .map(|repo| repo.key.clone());

        self.roots = discover(&dir, key.as_deref());
        self.directory = Some(dir);
    }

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
