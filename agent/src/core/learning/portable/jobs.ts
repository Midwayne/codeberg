import { createHash } from 'node:crypto';

import { stableId } from '../store/identity.js';
import type { KnowledgeArtifact } from '../types.js';
import { fingerprint } from './sources.js';

/** One sync job and one backfill job, each requeued rather than duplicated. */
export const PORTABLE_SYNC_ID = 'portable-sync';

export const PORTABLE_BACKFILL_ID = 'portable-backfill';

export function portableSyncJobId(): string {
  return stableId('job', 'sync_portable', PORTABLE_SYNC_ID);
}

export function portableBackfillJobId(): string {
  return stableId('job', 'rewrite_portable', PORTABLE_BACKFILL_ID);
}

/** Identifies a batch, so a batch that failed for good is not retried until it changes. */
export function batchSignature(batch: KnowledgeArtifact[]): string {
  const parts = batch.map((artifact) => `${artifact.id}:${fingerprint(artifact)}`);

  return createHash('sha256').update(parts.join('\n')).digest('hex').slice(0, 32);
}
