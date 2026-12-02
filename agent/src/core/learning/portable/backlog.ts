import type { KnowledgeArtifact } from '../types.js';
import { fingerprint } from './sources.js';
import type { PortableEntry } from './types.js';

/** Current findings that still need a model rewrite, in pack order. */
export function backlog(
  sources: KnowledgeArtifact[],
  entries: PortableEntry[],
  skipped: Record<string, string>,
): KnowledgeArtifact[] {
  const written = new Map(
    entries.map((entry) => [entry.source.artifact_id, entry.source.fingerprint]),
  );

  return sources.filter((artifact) => {
    if (artifact.category === 'procedures') return false;

    const print = fingerprint(artifact);

    return written.get(artifact.id) !== print && skipped[artifact.id] !== print;
  });
}

/** Procedures whose converted entry is missing or out of date. */
export function staleProcedures(
  sources: KnowledgeArtifact[],
  entries: PortableEntry[],
): KnowledgeArtifact[] {
  const written = new Map(
    entries.map((entry) => [entry.source.artifact_id, entry.source.fingerprint]),
  );

  return sources.filter(
    (artifact) =>
      artifact.category === 'procedures' && written.get(artifact.id) !== fingerprint(artifact),
  );
}

/** Keep skip marks only for findings that still exist. */
export function pruneSkipped(
  skipped: Record<string, string>,
  sources: KnowledgeArtifact[],
): Record<string, string> {
  const ids = new Set(sources.map((artifact) => artifact.id));

  return Object.fromEntries(Object.entries(skipped).filter(([id]) => ids.has(id)));
}
