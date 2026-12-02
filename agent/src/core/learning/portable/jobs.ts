import { stableId } from '../store/identity.js';

/** One sync job and one backfill job, each requeued rather than duplicated. */
export const PORTABLE_SYNC_ID = 'portable-sync';

export const PORTABLE_BACKFILL_ID = 'portable-backfill';

export function portableSyncJobId(): string {
  return stableId('job', 'sync_portable', PORTABLE_SYNC_ID);
}

export function portableBackfillJobId(): string {
  return stableId('job', 'rewrite_portable', PORTABLE_BACKFILL_ID);
}
