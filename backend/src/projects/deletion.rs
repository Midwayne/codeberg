//! Persist removal before cleanup and restore the catalog if cleanup fails.

use super::{Catalog, Manager, Project};
use crate::api::{Error, Result, FORBIDDEN, INVALID};
use crate::index;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use std::{fs, io};

enum Removal {
    All,
    Index,
}

impl Catalog {
    fn remove(&mut self, position: usize) -> Project {
        let project = self.projects.remove(position);
        let mut removed = json!({ "id": project.id });

        if let Some(legacy) = project.extra.get("legacyIndex") {
            removed["legacyIndex"] = legacy.clone();
        }

        self.removed.push(removed);

        if self.default_id == project.id {
            self.default_id = self
                .projects
                .first()
                .map(|project| project.id.clone())
                .unwrap_or_default();
        }

        project
    }
}

impl Manager {
    pub(super) fn delete(&mut self, position: usize, mode: &str) -> Result<Response> {
        let removal = match mode {
            "all" => Removal::All,
            "index" => Removal::Index,
            _ => return Err(INVALID.with("choose deletion mode: index or all")),
        };

        let mut next = self.data.clone();
        let project = next.remove(position);
        let dir = self.project_dir(&project.id);

        if self.home.join("projects").is_symlink()
            || dir.is_symlink()
            || project.roots.iter().any(|repo| repo.root.starts_with(&dir))
        {
            return Err(
                FORBIDDEN.with("project data overlaps a project directory; delete it manually")
            );
        }

        if self
            .active
            .get(&project.id)
            .is_some_and(|runtime| Arc::strong_count(runtime) > 1)
        {
            return Err(Error::new(
                409,
                "PROJECT_BUSY",
                "project is busy; retry when its requests finish",
            ));
        }

        let previous = self.data.clone();
        self.save(next)?;
        self.active.remove(&project.id);

        if let Err(error) = self.cleanup(&project, &dir, removal) {
            self.save(previous)?;
            return Err(error.into());
        }

        Ok(Json(self.view()).into_response())
    }

    fn cleanup(&self, project: &Project, dir: &Path, removal: Removal) -> io::Result<()> {
        index::clear_remote(&self.parsed_path(&project.id), &project.roots)?;

        if self.startup_id.as_ref() == Some(&project.id) {
            if let Some(base) = self
                .worker
                .as_ref()
                .and_then(|worker| worker.cache.as_ref())
            {
                let mut path = base.as_os_str().to_owned();
                path.push(".rust-v1");

                if Path::new(&path).is_file() {
                    fs::remove_file(path)?;
                }
            }
        }

        match removal {
            Removal::All => ignore_missing(fs::remove_dir_all(dir)),
            Removal::Index => {
                ignore_missing(fs::remove_dir_all(dir.join("index")))?;
                ignore_missing(fs::remove_file(dir.join("rust-index.rust-v1")))
            }
        }
    }
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
