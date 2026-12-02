import { stableId } from '../store/identity.js';

/** One sync job id, requeued on each trigger; rewrites are one job per finding. */
export const PORTABLE_SYNC_ID = 'portable-sync';

export function portableRewriteJobId(artifactId: string): string {
  return stableId('job', 'rewrite_portable', artifactId);
}

export function portableSyncJobId(): string {
  return stableId('job', 'sync_portable', PORTABLE_SYNC_ID);
}
