//! Presence checks for stopped synthetic catalogs. Never initialize a handler.
use super::Catalog;
use crate::session_files::{directory, regular, subdirectory};
use serde::Serialize;
use std::fs::File;
use std::io;
use std::path::Path;

#[derive(Default, Serialize)]
pub struct QueueDiscovery {
    pub pending: Vec<String>,
    pub failed: Vec<String>,
}

/// Scan one project at a time so descriptors stay bounded independently of
/// catalog size. Keep failures separate from projects without queued work.
pub fn discover_queues(home: &Path) -> io::Result<QueueDiscovery> {
    let home = directory(home)?;
    let Some(file) = optional(regular(&home, "projects.json"))? else {
        return Ok(QueueDiscovery::default());
    };

    let catalog: Catalog = serde_json::from_reader(file)?;
    catalog.validate()?;

    let Some(projects) = optional(subdirectory(&home, "projects"))? else {
        return Ok(QueueDiscovery::default());
    };

    let mut discovery = QueueDiscovery::default();
    for project in catalog.projects {
        match has_queue(&projects, &project.id) {
            Ok(true) => discovery.pending.push(project.id),
            Ok(false) => {}
            Err(_) => discovery.failed.push(project.id),
        }
    }

    Ok(discovery)
}

fn has_queue(projects: &File, id: &str) -> io::Result<bool> {
    let Some(project) = optional(subdirectory(projects, id))? else {
        return Ok(false);
    };
    let Some(sessions) = optional(subdirectory(&project, "web-sessions"))? else {
        return Ok(false);
    };

    let scheduled = match optional(subdirectory(&sessions, ".schedules"))? {
        Some(folder) => optional(regular(&folder, "queue.json"))?.is_some(),
        None => false,
    };

    // A malformed background path still matters when a schedule is present.
    let jobs = optional(subdirectory(&sessions, ".jobs"))?.is_some();
    Ok(scheduled || jobs)
}

fn optional(file: io::Result<File>) -> io::Result<Option<File>> {
    match file {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
