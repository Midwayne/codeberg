//! Scoped `.context/` file store preventing path traversal and symlink escapes.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

use chrono::Utc;

use super::limits::{content_hash, safe_segment};
use super::path::prepare_write_path;
pub use super::path::ContextError;
use super::safe_io::{is_symlink_or_reparse, open_write_nofollow, WriteOpenMode};

static ATOMIC_SEQ: AtomicU64 = AtomicU64::new(0);

/// On-disk dynamic context store for history transcripts, spilled tool output, and logs.
pub struct ContextStore {
    root: PathBuf,
    extra: RwLock<Vec<PathBuf>>,
    cached_roots: RwLock<Option<Vec<PathBuf>>>,
}

impl ContextStore {
    /// Create `root` if needed and open a scoped context store anchored there.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, ContextError> {
        let root_path = root.as_ref().to_path_buf();

        if let Ok(meta) = fs::symlink_metadata(&root_path) {
            if is_symlink_or_reparse(&meta) || !meta.is_dir() {
                return Err(ContextError::PathDenied(root_path.display().to_string()));
            }
        } else {
            fs::create_dir_all(&root_path)?;
        }

        Ok(Self {
            root: root_path,
            extra: RwLock::new(Vec::new()),
            cached_roots: RwLock::new(None),
        })
    }

    /// Return the configured context root directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Permit reads under an additional directory (for example, a skill directory).
    pub fn allow(&self, root: impl AsRef<Path>) {
        let path = root.as_ref();

        if path.as_os_str().is_empty() {
            return;
        }

        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().map_or_else(|_| path.to_path_buf(), |cwd| cwd.join(path))
        };

        if let Ok(mut extra) = self.extra.write() {
            extra.push(resolved);
        }

        if let Ok(mut cache) = self.cached_roots.write() {
            *cache = None;
        }
    }

    /// Resolve `requested` to a canonical path inside an allowed root, or `None` if denied.
    pub fn resolve(&self, requested: &str) -> Option<PathBuf> {
        if requested.is_empty() || requested.contains('\0') {
            return None;
        }

        let candidate = if Path::new(requested).is_absolute() {
            PathBuf::from(requested)
        } else {
            self.root.join(requested)
        };

        let real = fs::canonicalize(candidate).ok()?;

        if self.is_allowed_cached(&real) {
            return Some(real);
        }

        // A root may have been created or moved after the cache was filled.
        if let Ok(mut cache) = self.cached_roots.write() {
            *cache = None;
        }

        self.is_allowed_cached(&real).then_some(real)
    }

    /// Write `body` to a validated relative path strictly inside the context root.
    pub async fn write_rel(&self, rel: &str, body: &str) -> Result<PathBuf, ContextError> {
        let abs = prepare_write_path(&self.root, rel)?;
        let mut file = open_write_nofollow(&abs, WriteOpenMode::Truncate)?
            .ok_or_else(|| ContextError::PathDenied(rel.to_owned()))?;
        file.write_all(body.as_bytes())?;
        file.flush()?;

        Ok(abs)
    }

    /// Atomically write `body` to a validated relative path via a sibling temp file and rename.
    pub(crate) async fn write_rel_atomic(
        &self,
        rel: &str,
        body: &str,
    ) -> Result<PathBuf, ContextError> {
        let abs = prepare_write_path(&self.root, rel)?;
        let parent = abs
            .parent()
            .ok_or_else(|| ContextError::InvalidPath(rel.to_owned()))?;
        let seq = ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".tmp.{}.{seq}", std::process::id()));

        let write_res = (|| -> Result<(), ContextError> {
            let mut file = open_write_nofollow(&tmp, WriteOpenMode::CreateNew)?
                .ok_or_else(|| ContextError::PathDenied(rel.to_owned()))?;
            file.write_all(body.as_bytes())?;
            file.flush()?;
            drop(file);
            fs::rename(&tmp, &abs)?;
            Ok(())
        })();

        if let Err(err) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }

        Ok(abs)
    }

    /// Store a content-addressed history transcript under `history/<hash>.txt`.
    pub async fn write_history(&self, transcript: &str) -> Result<PathBuf, ContextError> {
        let rel = format!("history/{}.txt", content_hash(transcript));

        self.write_rel(&rel, transcript).await
    }

    /// Store full tool output under `tools/<tool>-<hash>.txt` and index it once.
    pub async fn write_tool_output(
        &self,
        tool_name: &str,
        body: &str,
    ) -> Result<PathBuf, ContextError> {
        let rel = format!(
            "tools/{}-{}.txt",
            safe_segment(tool_name),
            content_hash(body)
        );
        let abs = prepare_write_path(&self.root, &rel)?;

        let created = match open_write_nofollow(&abs, WriteOpenMode::CreateNew)? {
            Some(mut file) => {
                file.write_all(body.as_bytes())?;
                file.flush()?;
                true
            }
            None => false,
        };

        if created {
            let index_path = prepare_write_path(&self.root, "tools/INDEX.txt")?;
            let mut index_file = open_write_nofollow(&index_path, WriteOpenMode::Append)?
                .ok_or_else(|| ContextError::PathDenied("tools/INDEX.txt".to_owned()))?;
            let line = format!("{tool_name}\t{}\n", abs.display());
            index_file.write_all(line.as_bytes())?;
            index_file.flush()?;
        }

        Ok(abs)
    }

    /// Append one terminal tool invocation and output to `terminals/<tool>.log`.
    pub async fn append_terminal(
        &self,
        tool_name: &str,
        args_summary: &str,
        output: &str,
    ) -> Result<PathBuf, ContextError> {
        let rel = format!("terminals/{}.log", safe_segment(tool_name));
        let abs = prepare_write_path(&self.root, &rel)?;
        let compact_args: String = args_summary
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(500)
            .collect();

        let entry = format!(
            "===== {} {tool_name} =====\n$ {compact_args}\n{output}\n",
            Utc::now().to_rfc3339()
        );

        let mut file = open_write_nofollow(&abs, WriteOpenMode::Append)?
            .ok_or(ContextError::PathDenied(rel))?;
        file.write_all(entry.as_bytes())?;
        file.flush()?;

        Ok(abs)
    }

    fn is_allowed_cached(&self, real: &Path) -> bool {
        if let Ok(cache) = self.cached_roots.read() {
            if let Some(roots) = cache.as_ref() {
                return roots.iter().any(|root| real.starts_with(root));
            }
        }

        let roots = self.compute_real_roots();
        let allowed = roots.iter().any(|root| real.starts_with(root));

        if let Ok(mut cache) = self.cached_roots.write() {
            *cache = Some(roots);
        }

        allowed
    }

    fn compute_real_roots(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();

        if let Ok(real) = fs::canonicalize(&self.root) {
            out.push(real);
        }

        if let Ok(extra) = self.extra.read() {
            for root in extra.iter() {
                if let Ok(real) = fs::canonicalize(root) {
                    out.push(real);
                }
            }
        }

        out
    }
}
