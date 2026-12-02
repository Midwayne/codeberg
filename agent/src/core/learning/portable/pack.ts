import type { LearningSettings } from '../preferences.js';
import type { ProfileNote } from '../profile/types.js';
import type { KnowledgeArtifact } from '../types.js';
import { fingerprint, sourceInfo } from './sources.js';
import type { PortableEntry, PortableMemoryPack } from './types.js';

/**
 * Pair each current finding with its rewrite. A rewrite of an older version
 * stays out until it is redone, so the pack never states what the code no longer does.
 */
export function assemblePack(
  sources: KnowledgeArtifact[],
  entries: PortableEntry[],
  notes: ProfileNote[],
  settings: LearningSettings,
  skipped: Record<string, string> = {},
  now = new Date(),
): PortableMemoryPack {
  const rewrites = new Map(entries.map((entry) => [entry.source.artifact_id, entry]));

  const included = sources.filter(
    (artifact) => rewrites.get(artifact.id)?.source.fingerprint === fingerprint(artifact),
  );

  // Procedures need no model; the next sync converts them, so they never wait for one.
  const missing = sources.filter(
    (artifact) => !included.includes(artifact) && artifact.category !== 'procedures',
  );
  const setAside = missing.filter((artifact) => skipped[artifact.id] === fingerprint(artifact));

  const shared = settings.profile && settings.portableNotes ? notes : [];

  return {
    schema_version: 2,
    record_type: 'codeberg_portable_memory',
    generated_at: now.toISOString(),
    repositories: newestCommits(included),
    // Confidence and provenance can change without a rewrite; always show the current ones.
    entries: included.map((artifact) => ({
      ...rewrites.get(artifact.id)!,
      source: sourceInfo(artifact),
    })),
    notes: shared
      .map(({ kind, statement, updated_at }) => ({ kind, statement, updated_at }))
      .sort((a, b) => b.updated_at.localeCompare(a.updated_at)),
    pending: missing.length - setAside.length,
    skipped: setAside.length,
  };
}

function newestCommits(artifacts: KnowledgeArtifact[]): Record<string, string> {
  const commits: Record<string, string> = {};
  const oldestFirst = [...artifacts].sort((a, b) => a.updated_at.localeCompare(b.updated_at));

  for (const artifact of oldestFirst) Object.assign(commits, artifact.source_commits);

  return Object.fromEntries(Object.entries(commits).sort(([a], [b]) => a.localeCompare(b)));
}
