//! Skill directory allowlisting and overflow `skills/INDEX.md` publishing for `ContextStore`.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use super::path::ContextError;
use super::safe_io::is_symlink_or_reparse;
use super::store::ContextStore;
use crate::prompts::SkillSummary;

/// Skills beyond this inline prompt cap are indexed in `<context_root>/skills/INDEX.md`.
pub const MAX_INLINE_SKILLS: usize = 30;

/// Allows each skill's directory for `context_read` and writes `skills/INDEX.md` when needed.
///
/// When `skills.len() <= MAX_INLINE_SKILLS`, any stale `skills/INDEX.md` is removed.
pub async fn publish_skills(
    store: &ContextStore,
    skills: &[SkillSummary],
) -> Result<(), ContextError> {
    for skill in skills {
        if let Some(dir) = Path::new(&skill.file).parent() {
            if !dir.as_os_str().is_empty() {
                store.allow(dir);
            }
        }
    }

    if skills.len() > MAX_INLINE_SKILLS {
        let index = skills
            .iter()
            .map(|skill| format!("## {}\n{}\n{}\n", skill.name, skill.description, skill.file))
            .collect::<Vec<_>>()
            .join("\n");

        store.write_rel("skills/INDEX.md", &index).await?;
    } else {
        remove_stale_index(store)?;
    }

    Ok(())
}

fn remove_stale_index(store: &ContextStore) -> Result<(), ContextError> {
    let root = store.root();

    match fs::symlink_metadata(root) {
        Ok(meta) if is_symlink_or_reparse(&meta) || !meta.is_dir() => {
            return Err(ContextError::PathDenied("skills/INDEX.md".to_owned()));
        }
        Ok(_) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(ContextError::Io(err)),
    }

    let skills_dir = root.join("skills");

    match fs::symlink_metadata(&skills_dir) {
        Ok(meta) if is_symlink_or_reparse(&meta) || !meta.is_dir() => {
            return Err(ContextError::PathDenied("skills/INDEX.md".to_owned()));
        }
        Ok(_) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(ContextError::Io(err)),
    }

    let real_root = fs::canonicalize(root)?;
    let real_skills = fs::canonicalize(&skills_dir)?;

    if !real_skills.starts_with(&real_root) {
        return Err(ContextError::PathDenied("skills/INDEX.md".to_owned()));
    }

    let index_path = real_skills.join("INDEX.md");

    match fs::symlink_metadata(&index_path) {
        Ok(meta) if is_symlink_or_reparse(&meta) => {
            return Err(ContextError::PathDenied("skills/INDEX.md".to_owned()));
        }
        Ok(_) => match fs::remove_file(&index_path) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(ContextError::Io(err)),
        },
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(ContextError::Io(err)),
    }

    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    #[tokio::test]
    async fn remove_stale_index_rejects_symlinked_skills_directory() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let victim = outside.path().join("INDEX.md");
        fs::write(&victim, "keep me").unwrap();

        let store = ContextStore::open(dir.path().join("ctx")).unwrap();
        symlink(outside.path(), store.root().join("skills")).unwrap();

        let err = publish_skills(&store, &[]).await.unwrap_err();
        assert!(matches!(err, ContextError::PathDenied(_)));
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep me");
    }
}
