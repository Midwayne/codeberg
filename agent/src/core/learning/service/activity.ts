import { writeModuleLog } from '../../module-log.js';
import { syncWatcher } from './background.js';
import { requestPortableSync } from './portable.js';
import { jobEnabled } from './settings.js';
import type { KnowledgeJob } from '../types.js';
import type { LearningServiceState } from './state.js';

export function isWorking(state: LearningServiceState): boolean {
  return state.worker?.isRunning() ?? false;
}

export function isUpdating(state: LearningServiceState): boolean {
  return state.worker?.isProcessing() ?? false;
}

export async function activeJobs(state: LearningServiceState): Promise<number> {
  const now = Date.now();
  const [pending, processing] = await Promise.all([
    state.queue.list('pending'),
    state.queue.list('processing'),
  ]);

  return [
    ...pending.filter((job) => !job.next_attempt_at || Date.parse(job.next_attempt_at) <= now),
    ...processing,
  ].filter((job) => jobEnabled(state, job)).length;
}

export async function waitForCurrent(state: LearningServiceState): Promise<void> {
  await state.worker?.waitForCurrent();
  await syncWatcher(state);
}

const PORTABLE_JOBS: KnowledgeJob['type'][] = ['sync_portable', 'rewrite_portable'];

/** Portable jobs only read knowledge and write their own files, so maintenance waits them out. */
function blocksMaintenance(state: LearningServiceState, job: KnowledgeJob): boolean {
  return !PORTABLE_JOBS.includes(job.type) && jobEnabled(state, job);
}

async function blockingJobs(state: LearningServiceState): Promise<boolean> {
  const [pending, processing] = await Promise.all([
    state.queue.list('pending'),
    state.queue.list('processing'),
  ]);

  return [...pending, ...processing].some((job) => blocksMaintenance(state, job));
}

export async function withMaintenance<T>(
  state: LearningServiceState,
  action: () => Promise<T>,
): Promise<T> {
  if (state.maintenance || state.checking) throw new Error('learning is busy');

  // Claimed before any await, so two requests can never both pass this check.
  state.maintenance = true;
  try {
    if (isWorking(state) && (await blockingJobs(state))) throw new Error('learning is busy');
  } catch (error) {
    state.maintenance = false;
    throw error;
  }

  state.worker?.pause();
  try {
    // A portable batch already running finishes first; the backfill resumes afterwards.
    await state.worker?.waitForCurrent();
    if (await blockingJobs(state)) throw new Error('learning is busy');

    return await action();
  } finally {
    state.maintenance = false;
    // Cleanup may have deleted findings; take them out of the shared pack even if
    // the watcher update fails.
    await requestPortableSync(state).catch((error: unknown) => {
      writeModuleLog('learning-agent', 'portable_sync_request_failed', { error: String(error) });
    });

    try {
      await syncWatcher(state);
    } catch (error) {
      writeModuleLog('learning-agent', 'watcher_update_failed', { error: String(error) });
    } finally {
      state.worker?.resume();
    }
  }
}
