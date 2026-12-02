import type { KnowledgeArtifact } from '../types.js';
import { artifactFingerprint } from './revision.js';
import type { DreamingReport } from './types.js';

/** Resolve dependent views without writing canonical knowledge; every input must remain fresh. */
export function projectDreamingKnowledge(
  artifacts: KnowledgeArtifact[],
  reports: DreamingReport[],
  freshIds: Set<string>,
): KnowledgeArtifact[] {
  return projectDreaming(artifacts, reports, freshIds).artifacts;
}

/**
 * The projected knowledge, plus which applied reports are still in effect. A
 * report stops applying once a finding it changed is changed again or goes stale.
 */
export function projectDreaming(
  artifacts: KnowledgeArtifact[],
  reports: DreamingReport[],
  freshIds: Set<string>,
): { artifacts: KnowledgeArtifact[]; inEffect: Set<string> } {
  const available = new Set(freshIds);
  const current = new Map(artifacts.map((artifact) => [artifact.id, artifact]));
  const applied = reports
    .filter((report) => report.status === 'applied')
    .sort(
      (a, b) =>
        a.decisions[0].timestamp.localeCompare(b.decisions[0].timestamp) ||
        a.id.localeCompare(b.id),
    );

  const remaining = new Set(applied);
  for (;;) {
    let progressed = false;
    for (const report of remaining) {
      if (
        !report.changes.every(({ before }) => {
          const artifact = current.get(before.id);

          return (
            artifact &&
            available.has(before.id) &&
            artifactFingerprint(artifact) === artifactFingerprint(before)
          );
        })
      )
        continue;

      for (const { after } of report.changes) {
        current.set(after.id, after);
        if (after.status === 'archived') available.delete(after.id);
      }

      remaining.delete(report);
      progressed = true;
    }

    if (!progressed) break;
  }

  const inEffect = new Set(applied.filter((report) => !remaining.has(report)).map((r) => r.id));

  return { artifacts: [...current.values()], inEffect };
}
