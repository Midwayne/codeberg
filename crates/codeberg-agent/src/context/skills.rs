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
    let index_path = store.root().join("skills").join("INDEX.md");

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
