//! Portable memory pack file store (`portable/entries`, `memory.md`, `memory.json`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::LearningError;
use crate::io::{read_json_optional, resolve_contained_path, write_json_atomic};
use crate::knowledge::artifact_io::write_text_atomic;
use crate::knowledge::portable_pack::assemble_pack;
use crate::knowledge::portable_types::{PortableEntry, PortableMemoryPack, PortableNote};
use crate::knowledge::types::KnowledgeArtifact;
use crate::settings::LearningSettings;

pub use crate::knowledge::portable_format::{
    ensure_portable_active, format_portable_pack, PortableFormat,
};
pub use crate::knowledge::portable_markdown::render_portable_markdown;

/// Persists rewritten portable entries, skip marks, and published `memory.{md,json}` packs.
#[derive(Debug, Clone)]
pub struct PortableStore {
    root: PathBuf,
}

impl PortableStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn markdown_path(&self) -> PathBuf {
        self.root.join("portable/memory.md")
    }

    pub fn json_path(&self) -> PathBuf {
        self.root.join("portable/memory.json")
    }

    pub fn put_entry(&self, entry: &PortableEntry) -> Result<(), LearningError> {
        validate_safe_id(&entry.source.artifact_id)?;
        let rel =
            PathBuf::from("portable/entries").join(format!("{}.json", entry.source.artifact_id));
        write_json_atomic(&self.root, &rel, entry)
    }

    pub fn list_entries(&self) -> Result<Vec<PortableEntry>, LearningError> {
        let rel = PathBuf::from("portable/entries");
        let dir = resolve_contained_path(&self.root, &rel)?;

        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(LearningError::Storage(err.to_string())),
        };

        let mut out = Vec::new();

        for item in entries.flatten() {
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };

            if !name.ends_with(".json") {
                continue;
            }

            if let Ok(Some(entry)) =
                read_json_optional::<PortableEntry>(&self.root, &rel.join(name))
            {
                if validate_safe_id(&entry.source.artifact_id).is_ok() {
                    out.push(entry);
                }
            }
        }

        Ok(out)
    }

    pub fn skipped(&self) -> Result<BTreeMap<String, String>, LearningError> {
        Ok(read_json_optional::<BTreeMap<String, String>>(
            &self.root,
            Path::new("portable/skipped.json"),
        )?
        .unwrap_or_default())
    }

    pub fn set_skipped(&self, skipped: &BTreeMap<String, String>) -> Result<(), LearningError> {
        write_json_atomic(&self.root, Path::new("portable/skipped.json"), skipped)
    }

    /// Assembles the current pack without modifying published files on disk.
    pub fn assemble(
        &self,
        sources: &[KnowledgeArtifact],
        notes: &[PortableNote],
        settings: &LearningSettings,
    ) -> Result<PortableMemoryPack, LearningError> {
        let entries = self.list_entries()?;
        let skipped = self.skipped()?;

        Ok(assemble_pack(sources, &entries, notes, settings, &skipped))
    }

    /// Writes `portable/memory.json` and `portable/memory.md` atomically when opted in.
    pub fn publish(
        &self,
        pack: &PortableMemoryPack,
        settings: &LearningSettings,
    ) -> Result<(), LearningError> {
        ensure_portable_active(settings)?;

        let json_pack = format_portable_pack(pack, PortableFormat::Json)?;
        let md_pack = format_portable_pack(pack, PortableFormat::Markdown)?;

        let json_text = String::from_utf8(json_pack.body)
            .map_err(|err| LearningError::Storage(err.to_string()))?;
        let md_text = String::from_utf8(md_pack.body)
            .map_err(|err| LearningError::Storage(err.to_string()))?;

        write_text_atomic(&self.root, Path::new("portable/memory.json"), &json_text)?;
        write_text_atomic(&self.root, Path::new("portable/memory.md"), &md_text)?;

        Ok(())
    }

    /// Removes published pack files while keeping individual entry rewrites cached.
    pub fn remove_pack(&self) -> Result<(), LearningError> {
        for rel in ["portable/memory.md", "portable/memory.json"] {
            let target = resolve_contained_path(&self.root, Path::new(rel))?;

            match fs::remove_file(&target) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(LearningError::Storage(err.to_string())),
            }
        }

        Ok(())
    }
}

fn validate_safe_id(id: &str) -> Result<(), LearningError> {
    let valid = !id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');

    if valid {
        Ok(())
    } else {
        Err(LearningError::InvalidInput(format!(
            "invalid knowledge id: {id}"
        )))
    }
}
