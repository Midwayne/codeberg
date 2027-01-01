//! Conversation-lifetime evidence ledger matching `agent/src/core/evidence.ts`.

use std::collections::{HashSet, LinkedList};

use serde::{Deserialize, Serialize};

/// Default maximum number of retrieved chunks retained in the rendered ledger.
pub const DEFAULT_LEDGER_MAX: usize = 40;

/// Compact citation metadata for one retrieved code chunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceHit {
    pub repo: Option<String>,
    pub id: u64,
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub symbol: Option<String>,
}

impl EvidenceHit {
    /// Returns the composite key `(repo, id)` or fallback path/line key when `id == 0`.
    pub fn chunk_key(&self) -> String {
        let repo = self.repo.as_deref().unwrap_or("");

        if self.id > 0 {
            format!("{repo}#{}", self.id)
        } else {
            format!("{repo}#{}:{}-{}", self.path, self.start_line, self.end_line)
        }
    }

    /// Formats the hit location as `[repo] path:start-end` or `path:start-end`.
    pub fn format_location(&self) -> String {
        let range = if self.start_line > 0 && self.end_line >= self.start_line {
            format!("{}:{}-{}", self.path, self.start_line, self.end_line)
        } else {
            self.path.clone()
        };

        match self.repo.as_deref().filter(|r| !r.is_empty()) {
            Some(repo) => format!("[{repo}] {range}"),
            None => range,
        }
    }
}

/// Deduplicated, bounded index of retrieved chunks injected at the turn tail.
#[derive(Debug, Clone)]
pub struct EvidenceLedger {
    seen: HashSet<String>,
    entries: LinkedList<EvidenceHit>,
    max: usize,
}

impl Default for EvidenceLedger {
    fn default() -> Self {
        Self::new(DEFAULT_LEDGER_MAX)
    }
}

impl EvidenceLedger {
    /// Creates an empty ledger retaining at most `max` rendered rows.
    pub fn new(max: usize) -> Self {
        Self {
            seen: HashSet::new(),
            entries: LinkedList::new(),
            max,
        }
    }

    /// Inserts unseen chunks while preserving first-seen insertion order.
    pub fn add(&mut self, results: &[EvidenceHit]) {
        for hit in results {
            let key = hit.chunk_key();

            if self.seen.insert(key) {
                self.entries.push_back(hit.clone());
            }
        }
    }

    /// Returns the total number of distinct chunks recorded.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no chunks have been recorded yet.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Renders the newest `max` entries most-recent-first, or `None` when empty.
    pub fn render(&self) -> Option<String> {
        if self.entries.is_empty() || self.max == 0 {
            return None;
        }

        let rows: Vec<String> = self
            .entries
            .iter()
            .rev()
            .take(self.max)
            .map(
                |hit| match hit.symbol.as_deref().filter(|s| !s.is_empty()) {
                    Some(symbol) => format!("- {} {symbol}", hit.format_location()),
                    None => format!("- {}", hit.format_location()),
                },
            )
            .collect();

        Some(format!(
            "<evidence_ledger>\nCode already retrieved this conversation (reference it directly; search again only if you need fresh content):\n{}\n</evidence_ledger>",
            rows.join("\n")
        ))
    }
}

/// Deduplicates retrieved evidence hits by `chunk_key`, preserving first occurrence.
pub fn dedupe_hits(results: &[EvidenceHit]) -> Vec<EvidenceHit> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for hit in results {
        if seen.insert(hit.chunk_key()) {
            out.push(hit.clone());
        }
    }

    out
}
