//! Select a remote provider and scope its data to one project and model.

use super::{pgvector::PgVector, qdrant::Qdrant};
use crate::embeddings::Cache;
use crate::index::Chunk;
use crate::workspace::Repo;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::{env, io};

// Remote indexes use their own namespace because the C indexer assigned
// different numeric chunk IDs. Only embeddings and local IDs leave the host.
pub(super) enum Remote {
    Qdrant(Qdrant),
    Postgres(PgVector),
}

pub(in crate::index) fn backend() -> &'static str {
    match crate::settings::word("CBERG_INDEX_BACKEND").as_str() {
        "qdrant" => "qdrant",
        "postgres" | "pgvector" => "pgvector",
        "usearch" | "" => "usearch",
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

/// Collection names owned by one project. The identity is the project's index
/// directory, so adding or removing a repository keeps the same collection.
pub(in crate::index) struct Namespace {
    prefix: String,
    legacy: Vec<String>,
}

impl Namespace {
    /// `store` is the project's parsed-index path; routers without a project
    /// (tests, direct runs) fall back to the configured roots.
    pub(in crate::index) fn new(store: Option<&Path>, repos: &[Repo]) -> Self {
        let mut digest = Sha256::new();

        match store.and_then(Path::parent) {
            Some(dir) => digest.update(dir.as_os_str().as_encoded_bytes()),
            None => {
                for repo in repos {
                    digest.update(repo.root.as_os_str().as_encoded_bytes());
                    digest.update([0]);
                }
                digest.update(env::var("CBERG_INDEX_PATH").unwrap_or_default());
            }
        }

        let legacy = store
            .map(|path| legacy_names(path, repos))
            .unwrap_or_default();

        Self {
            prefix: format!("codeberg_rust_{:.16}_", format!("{:x}", digest.finalize())),
            legacy,
        }
    }

    pub(super) fn collection(&self, dims: usize) -> String {
        format!("{}{dims}", self.prefix)
    }

    // Match only complete, locally derived names. No identifier from a catalog
    // or remote response ever enters SQL.
    pub(super) fn owns(&self, name: &str) -> bool {
        let current = name
            .strip_prefix(&self.prefix)
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()));

        current || self.legacy.iter().any(|legacy| legacy == name)
    }
}

/// The C indexer named each root's collection `codeberg_<xxh3(<base>.<xxh3(root)>)>`,
/// with `<base>` the project's `codeberg.usearch` path. Rust never reads them.
fn legacy_names(store: &Path, repos: &[Repo]) -> Vec<String> {
    let Some(base) = store.to_str().and_then(|path| path.strip_suffix(".parsed")) else {
        return Vec::new();
    };

    repos
        .iter()
        .filter_map(|repo| repo.root.to_str())
        .map(|root| {
            format!(
                "codeberg_{}",
                short_hash(&format!("{base}.{}", short_hash(root)))
            )
        })
        .collect()
}

fn short_hash(text: &str) -> String {
    let digest = xxhash_rust::xxh3::xxh3_128(text.as_bytes()) as u64;
    digest
        .to_le_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Remote {
    pub(super) fn open(namespace: &Namespace, dims: usize) -> io::Result<Option<Self>> {
        let name = namespace.collection(dims);

        let remote = match backend() {
            "usearch" => return Ok(None),
            "qdrant" => Self::Qdrant(Qdrant::open(&name, dims)?),
            "pgvector" => Self::Postgres(PgVector::open(name, dims)?),
            _ => return Err(io::Error::other("invalid CBERG_INDEX_BACKEND")),
        };

        // Retire other dimensions and the C indexer's collections for this project.
        if let Err(error) = clear_matching(|name| namespace.owns(name) && name != remote.name()) {
            eprintln!("Could not remove stale remote vectors: {error}");
        }

        Ok(Some(remote))
    }

    fn name(&self) -> &str {
        match self {
            Self::Qdrant(q) => q.name(),
            Self::Postgres(db) => db.name(),
        }
    }

    /// Make the collection hold exactly `rows`.
    pub(super) fn replace(&self, rows: &[&Chunk], cache: &Cache) -> io::Result<()> {
        match self {
            Self::Qdrant(q) => q.replace(rows, cache),
            Self::Postgres(db) => db.replace(rows, cache),
        }
    }

    pub(super) fn update(
        &self,
        added: &[&Chunk],
        removed: &[u64],
        cache: &Cache,
    ) -> io::Result<()> {
        match self {
            Self::Qdrant(q) => q.update(added, removed, cache),
            Self::Postgres(db) => db.update(added, removed, cache),
        }
    }

    /// The nearest points, optionally restricted to `allowed` IDs.
    pub(super) fn nearest(
        &self,
        vector: &[f32],
        limit: usize,
        allowed: Option<&[u64]>,
    ) -> io::Result<Vec<(u64, f32)>> {
        if allowed.is_some_and(<[u64]>::is_empty) {
            return Ok(vec![]);
        }

        match self {
            Self::Qdrant(q) => q.nearest(vector, limit, allowed),
            Self::Postgres(db) => db.nearest(vector, limit, allowed),
        }
    }
}

pub(in crate::index) fn clear(namespace: &Namespace) -> io::Result<()> {
    clear_matching(|name| namespace.owns(name))
}

fn clear_matching(owned: impl Fn(&str) -> bool) -> io::Result<()> {
    match backend() {
        "usearch" => Ok(()),
        "qdrant" => super::qdrant::clear(owned),
        "pgvector" => super::pgvector::clear(owned),
        _ => Err(failed(())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_namespace_survives_root_changes_and_owns_legacy_names() {
        let store = Path::new("/home/u/.codeberg/projects/p-1/index/codeberg.usearch.parsed");
        let repo = |root: &str| Repo {
            key: "k".into(),
            root: root.into(),
        };

        let one = Namespace::new(Some(store), &[repo("/src/a")]);
        let two = Namespace::new(Some(store), &[repo("/src/a"), repo("/src/b")]);

        assert_eq!(one.collection(768), two.collection(768));
        assert!(two.owns(&two.legacy[1]));
        // Computed independently with Python's xxhash package.
        assert_eq!(two.legacy[0], "codeberg_b67d0133ef5ab1c6");
        assert!(!two.owns("codeberg_rust_other_768"));
    }
}
