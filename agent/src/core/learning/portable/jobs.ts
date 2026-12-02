import { createHash } from 'node:crypto';

import { stableId } from '../store/identity.js';
import type { DurableJobQueue } from '../queue.js';
import type { KnowledgeArtifact } from '../types.js';
import { BACKFILL_BATCH } from './rewrite.js';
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

/** Identifies a backfill batch, so a batch that failed is not retried until it changes. */
export function batchSignature(batch: KnowledgeArtifact[]): string {
  const parts = batch.map((artifact) => `${artifact.id}:${fingerprint(artifact)}`);

  return createHash('sha256').update(parts.join('\n')).digest('hex').slice(0, 32);
}

/**
 * A backfill that failed stays failed until its next batch changes; outages are
 * retried by the queue's outage recovery, so a sync never resets its attempts.
 */
export async function backfillBlocked(
  queue: DurableJobQueue,
  todo: KnowledgeArtifact[],
): Promise<boolean> {
  const job = await queue.get(portableBackfillJobId());

  return (
    job?.status === 'failed' &&
    job.source_revision === batchSignature(todo.slice(0, BACKFILL_BATCH))
  );
}
