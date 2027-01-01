//! Entry creation, deduplication, and retirement logic for the working list.

use std::collections::HashSet;

use super::types::{
    AddResult, DuplicateEntry, NewEntry, RetireInput, RetireResult, RetiredInfo, WorklistData,
    WorklistEntry, WorklistError, MAX_ADD_ITEMS, MAX_ENTRY_CHARS, MAX_WORKLIST_ENTRIES,
};

const MAX_TAGS: usize = 8;
const MAX_TAG_CHARS: usize = 40;
const MAX_REASON_CHARS: usize = 500;

/// Record new items, skipping exact active duplicates and honoring `MAX_WORKLIST_ENTRIES`.
pub fn add_entries(
    data: &mut WorklistData,
    items: &[NewEntry],
    by: Option<&str>,
    now: &str,
) -> Result<AddResult, WorklistError> {
    let cleaned = validate_items(items)?;
    let mut added = Vec::new();
    let mut duplicates = Vec::new();
    let mut not_added = Vec::new();

    for item in cleaned {
        if let Some(existing) = data
            .entries
            .iter()
            .find(|entry| entry.retired.is_none() && entry.text == item.text)
        {
            duplicates.push(DuplicateEntry {
                text: item.text,
                id: existing.id.clone(),
            });
            continue;
        }

        if data.entries.len() >= MAX_WORKLIST_ENTRIES {
            not_added.push(item.text);
            continue;
        }

        let entry = build_entry(data, item, by, now);
        data.entries.push(entry.clone());
        added.push(entry);
    }

    let note = if not_added.is_empty() {
        None
    } else {
        Some(format!(
            "The working list is full ({MAX_WORKLIST_ENTRIES} entries). The entries in added were saved; the ones in notAdded were not."
        ))
    };

    Ok(AddResult {
        added,
        duplicates,
        not_added: (!not_added.is_empty()).then_some(not_added),
        note,
    })
}

/// Mark an active entry retired and optionally record a linked correction entry.
pub fn retire_entry(
    data: &mut WorklistData,
    input: &RetireInput,
    by: Option<&str>,
    now: &str,
) -> Result<RetireResult, WorklistError> {
    let index = data
        .entries
        .iter()
        .position(|entry| entry.id == input.id)
        .ok_or_else(|| {
            WorklistError::NotFound(format!(
                "No working-list entry {}. Call worklist_read to see the ids.",
                input.id
            ))
        })?;

    if data.entries[index].retired.is_some() {
        return Err(WorklistError::Conflict(format!(
            "Entry {} is already retired.",
            input.id
        )));
    }

    let reason = input.reason.as_deref().and_then(|raw| {
        let trimmed: String = raw.trim().chars().take(MAX_REASON_CHARS).collect();
        (!trimmed.is_empty()).then_some(trimmed)
    });

    if input.correction.is_some() && data.entries.len() >= MAX_WORKLIST_ENTRIES {
        return Err(WorklistError::Conflict(format!(
            "The working list is full ({MAX_WORKLIST_ENTRIES} entries). Retire without a correction to keep it within the limit."
        )));
    }

    let correction = if let Some(correction_text) = &input.correction {
        let inherited_tags = data.entries[index].tags.clone();
        let validated = validate_items(&[NewEntry {
            text: correction_text.clone(),
            tags: inherited_tags,
        }])?;
        let item = validated.into_iter().next().expect("validated single item");
        let entry = build_entry(data, item, by, now);
        data.entries.push(entry.clone());
        Some(entry)
    } else {
        None
    };

    data.entries[index].retired = Some(RetiredInfo {
        at: now.to_owned(),
        reason,
        replaced_by: correction.as_ref().map(|entry| entry.id.clone()),
    });

    Ok(RetireResult {
        retired: data.entries[index].clone(),
        correction,
    })
}

fn build_entry(
    data: &mut WorklistData,
    item: NewEntry,
    by: Option<&str>,
    now: &str,
) -> WorklistEntry {
    let id = format!("w{}", data.next);
    data.next += 1;

    WorklistEntry {
        id,
        text: item.text,
        tags: item.tags.filter(|tags| !tags.is_empty()),
        created_at: now.to_owned(),
        by: by.map(str::to_owned),
        retired: None,
    }
}

fn validate_items(items: &[NewEntry]) -> Result<Vec<NewEntry>, WorklistError> {
    if items.is_empty() {
        return Err(WorklistError::Validation(
            "Supply at least one item to record.".to_owned(),
        ));
    }

    if items.len() > MAX_ADD_ITEMS {
        return Err(WorklistError::Validation(format!(
            "Record at most {MAX_ADD_ITEMS} items per call."
        )));
    }

    let mut out = Vec::with_capacity(items.len());

    for item in items {
        let text = item.text.trim();

        if text.is_empty() {
            return Err(WorklistError::Validation(
                "Each item needs non-empty text.".to_owned(),
            ));
        }

        if text.chars().count() > MAX_ENTRY_CHARS {
            return Err(WorklistError::Validation(format!(
                "Keep each item under {MAX_ENTRY_CHARS} characters; split long findings or cite paths instead of quoting code."
            )));
        }

        out.push(NewEntry {
            text: text.to_owned(),
            tags: item.tags.as_deref().map(normalize_tags),
        });
    }

    Ok(out)
}

fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for raw in tags {
        let cleaned: String = raw
            .trim()
            .to_lowercase()
            .chars()
            .take(MAX_TAG_CHARS)
            .collect();

        if !cleaned.is_empty() && seen.insert(cleaned.clone()) {
            out.push(cleaned);

            if out.len() >= MAX_TAGS {
                break;
            }
        }
    }

    out
}
