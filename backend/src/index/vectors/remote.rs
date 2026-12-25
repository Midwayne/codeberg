//! Select a remote provider and scope its data to this project and model.

use super::{
    pgvector::{self, PgVector},
    qdrant::{self, Qdrant},
};
use crate::{index::Index, workspace::Repo};
use sha2::{Digest, Sha256};
use std::{env, io};

// Remote indexes use a separate namespace because the legacy daemon assigns
// different numeric chunk IDs. Only embeddings and local IDs leave the host.
pub(super) enum Remote {
    Qdrant(Qdrant),
    Postgres(PgVector),
}

pub(in crate::index) fn backend() -> &'static str {
    match env::var("CBERG_INDEX_BACKEND").as_deref() {
        Ok("qdrant") => "qdrant",
        Ok("postgres" | "pgvector") => "pgvector",
        Ok("usearch" | "") | Err(_) => "usearch",
        _ => "unsupported",
    }
}

pub(super) fn required(key: &str) -> io::Result<String> {
    env::var(key)
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other(format!("missing {key}")))
}

pub(super) fn failed<T>(_: T) -> io::Error {
    // Avoid including a URL or credentials in the daemon logs.
    io::Error::other("remote vector operation failed")
}

impl Remote {
    pub(super) fn publish(index: &Index, dims: usize, repos: &[Repo]) -> io::Result<Option<Self>> {
        let provider = backend();
        if provider == "usearch" {
            return Ok(None);
        }

        let name = format!("{}{dims}", namespace(repos));
        let rows: Vec<_> = index.chunks().collect();

        let remote = match provider {
            "qdrant" => {
                let service = Qdrant::new(&name)?;
                service.publish(&rows, dims)?;
                Remote::Qdrant(service)
            }
            "pgvector" => Self::Postgres(PgVector::publish(name, &rows, dims)?),
            _ => return Err(io::Error::other("invalid CBERG_INDEX_BACKEND")),
        };

        Ok(Some(remote))
    }

    pub(super) fn nearest(&self, vector: &[f32], allowed: &[u64]) -> io::Result<Vec<(u64, f32)>> {
        if allowed.is_empty() {
            return Ok(vec![]);
        }

        match self {
            Self::Qdrant(q) => q.nearest(vector, allowed),
            Self::Postgres(db) => db.nearest(vector, allowed),
        }
    }
}

fn namespace(repos: &[Repo]) -> String {
    let mut digest = Sha256::new();

    for repo in repos {
        digest.update(repo.root.as_os_str().as_encoded_bytes());
        digest.update([0]);
    }

    digest.update(env::var("CBERG_INDEX_PATH").unwrap_or_default());

    format!("codeberg_rust_{:.16}_", format!("{:x}", digest.finalize()))
}

// Match only a complete, locally derived namespace and a numeric dimension.
// No arbitrary identifiers from a catalog or remote response enter SQL.
pub(in crate::index) fn clear(repos: &[Repo]) -> io::Result<()> {
    let prefix = namespace(repos);
    let owned = |s: &str| {
        s.strip_prefix(&prefix)
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()))
    };

    match backend() {
        "usearch" => Ok(()),
        "qdrant" => qdrant::clear(owned),
        "pgvector" => pgvector::clear(&prefix, owned),
        _ => Err(failed(())),
    }
}
