import type { KnowledgeArtifact } from '../types.js';
import { byConfidence, fingerprint } from './sources.js';
import type { PortableEntry } from './types.js';

/** Current findings that still need a model rewrite, most useful first. */
export function backlog(
  sources: KnowledgeArtifact[],
  entries: PortableEntry[],
  skipped: Record<string, string>,
): KnowledgeArtifact[] {
  const written = writtenPrints(entries);

  const todo = sources.filter((artifact) => {
    if (artifact.category === 'procedures') return false;

    const print = fingerprint(artifact);

    return written.get(artifact.id) !== print && skipped[artifact.id] !== print;
  });

  return todo.sort(byConfidence);
}

/** Procedures whose converted entry is missing or out of date. */
export function staleProcedures(
  sources: KnowledgeArtifact[],
  entries: PortableEntry[],
): KnowledgeArtifact[] {
  const written = writtenPrints(entries);

  return sources.filter(
    (artifact) =>
      artifact.category === 'procedures' && written.get(artifact.id) !== fingerprint(artifact),
  );
}

/** Keep skip marks only for findings that still exist. */
export function pruneSkipped(
  skipped: Record<string, string>,
  existing: Set<string>,
): Record<string, string> {
  return Object.fromEntries(Object.entries(skipped).filter(([id]) => existing.has(id)));
}

/** Skip marks for the current version of each finding in a batch. */
export function markSkipped(
  skipped: Record<string, string>,
  batch: KnowledgeArtifact[],
): Record<string, string> {
  const marks = batch.map((artifact) => [artifact.id, fingerprint(artifact)] as const);

  return { ...skipped, ...Object.fromEntries(marks) };
}

function writtenPrints(entries: PortableEntry[]): Map<string, string> {
  return new Map(entries.map((entry) => [entry.source.artifact_id, entry.source.fingerprint]));
}
