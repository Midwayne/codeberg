import type { LearningServiceState } from './state.js';

/** Every caller records the outcome, so a failure clears as soon as any later sync works. */
export async function syncWatcher(state: LearningServiceState): Promise<void> {
  if (!state.knowledgeEnabled || !state.preferences.knowledgeRefresh || state.stopping) return;

  try {
    await state.sourceWatcher.sync();
    state.problems.delete(WATCHER_PROBLEM);
  } catch (error) {
    state.problems.set(WATCHER_PROBLEM, String(error));
    throw error;
  }
}

export const WATCHER_PROBLEM = 'watcher_update_failed';

// Durable writes can precede initialize. Starting a worker during replay can
// complete a job before reconciliation sees it and enqueue the same job twice.
export function wakeWorker(state: LearningServiceState): void {
  if (state.initialized) state.worker?.wake();
}
