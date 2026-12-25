use super::discovery::discover;
use super::routes::route;
use super::{Catalog, Manager, Project};
use crate::embeddings::WorkerConfig;
use crate::{api::build_router, workspace::parse_roots};
use axum::Router;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::{fs, io};

pub fn catalog(home: &Path, worker: Option<WorkerConfig>) -> io::Result<Router> {
    startup(home, "", worker)
}

pub fn startup(home: &Path, config: &str, worker: Option<WorkerConfig>) -> io::Result<Router> {
    let mut data: Catalog = match fs::read(home.join("projects.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Catalog {
            version: 1,
            projects: vec![],
            removed: vec![],
            default_id: String::new(),
            legacy_id: String::new(),
            extra: HashMap::new(),
        },
        Err(e) => return Err(e),
    };
    let valid_id = |id: &str| {
        id.len() == 18
            && id
                .strip_prefix("p-")
                .is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    if !data.legacy_id.is_empty() && !valid_id(&data.legacy_id) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut ids = std::collections::HashSet::new();
    for p in &mut data.projects {
        if p.roots.is_empty() || !valid_id(&p.id) || !ids.insert(p.id.clone()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(dir) = &p.directory {
            if dir.is_dir() {
                p.roots = discover(dir)
            }
        }
    }
    if data.version != 1
        || if ids.is_empty() {
            !data.default_id.is_empty()
        } else {
            !ids.contains(&data.default_id)
        }
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut manager = Manager {
        home: home.into(),
        data,
        worker,
        active: HashMap::new(),
        startup_id: None,
    };
    let roots = parse_roots(config)?;
    if !roots.is_empty() {
        let material = roots
            .iter()
            .map(|r| r.root.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\0");
        let id = format!(
            "p-{:.16}",
            format!("{:x}", Sha256::digest(material.as_bytes()))
        );
        let mut data = manager.data.clone();
        if !data.removed.iter().any(|p| p["id"] == id) {
            if !ids.contains(&id) {
                let name = if roots.len() > 1 {
                    "Existing workspace".into()
                } else {
                    roots[0]
                        .root
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                };
                if data.legacy_id.is_empty() {
                    data.legacy_id = id.clone()
                }
                data.projects.push(Project {
                    id: id.clone(),
                    name,
                    roots,
                    directory: None,
                    extra: HashMap::new(),
                });
            }
            data.default_id = id.clone();
            manager.startup_id = Some(id.clone());
            let router = build_router(
                config,
                manager.worker.clone(),
                Some(manager.parsed_path(&id)),
            )?;
            manager
                .active
                .insert(id, Arc::new(tokio::sync::OnceCell::new_with(Some(router))));
            manager
                .save(data)
                .map_err(|_| io::Error::other("could not persist startup project"))?;
        }
    }
    Ok(Router::new()
        .fallback(route)
        .with_state(Arc::new(Mutex::new(manager))))
}
