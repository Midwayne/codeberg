import { portableSyncJobId } from '../portable/jobs.js';
import { portableActive } from '../preferences.js';
import { wakeWorker } from './background.js';
import type { LearningServiceState } from './state.js';

/** How often a catch-up sync runs while Codeberg is open, for changes no job reported. */
export const PORTABLE_SYNC_INTERVAL_MS = 30 * 60_000;

function portableIdle(state: LearningServiceState): boolean {
  return !portableActive(state.preferences) || state.stopping || state.maintenance;
}

/** Sync now: settings or knowledge just changed. The sync itself makes no model calls. */
export async function requestPortableSync(state: LearningServiceState): Promise<void> {
  if (portableIdle(state)) return;

  await state.queue.enqueuePortableSync();
  wakeWorker(state);
}

/** Turning sharing off removes the pack files, so other agents stop reading old memory. */
export async function withdrawPortablePack(state: LearningServiceState): Promise<void> {
  if (!state.preferences.portable) await state.portable.files.removePack();
}

/** Catch up at intervals, e.g. after a cited file changed and hid a finding. */
export async function schedulePortableSync(
  state: LearningServiceState,
  now: Date = new Date(),
): Promise<void> {
  if (portableIdle(state)) return;

  const job = await state.queue.get(portableSyncJobId());
  if (job && ['pending', 'processing'].includes(job.status)) return;

  if (job && now.getTime() - Date.parse(job.updated_at) < PORTABLE_SYNC_INTERVAL_MS) return;

  await requestPortableSync(state);
}
