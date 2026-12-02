import { portableSyncJobId } from '../portable/jobs.js';
import { portableActive } from '../preferences.js';
import { writeModuleLog } from '../../module-log.js';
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

/** Turning sharing or learning off removes the pack files, so other agents stop reading old memory. */
export async function withdrawPortablePack(state: LearningServiceState): Promise<void> {
  if (portableActive(state.preferences)) return;

  const removal = state.portable.files.removePack().catch((error: unknown) => {
    writeModuleLog('learning-agent', 'portable_withdraw_failed', { error: String(error) });
  });

  // Usually immediate. If another process holds the pack lock, the removal finishes
  // in the background once it is released, without stalling a settings save.
  await Promise.race([
    removal,
    new Promise((resolve) => setTimeout(resolve, WITHDRAW_WAIT_MS).unref()),
  ]);
}

const WITHDRAW_WAIT_MS = 1_000;

/**
 * A remembered, forgotten or removed note reaches the pack at once. Notes need
 * no model, so this rebuilds directly instead of going through the queue.
 */
export function notesChanged(state: LearningServiceState): void {
  if (portableIdle(state) || !state.preferences.portableNotes) return;

  void state.portable.build().catch((error: unknown) => {
    writeModuleLog('learning-agent', 'portable_notes_rebuild_failed', { error: String(error) });
  });
}

/** Catch up at intervals, e.g. after a cited file changed and hid a finding. */
export async function schedulePortableSync(
  state: LearningServiceState,
  now: Date = new Date(),
): Promise<void> {
  if (portableIdle(state)) return;

  // A consolidation decision made from the CLI changes knowledge without this process knowing.
  const decisions = state.dreamingReports.revision();
  if (decisions !== state.seenDecisionRevision) {
    state.seenDecisionRevision = decisions;

    return requestPortableSync(state);
  }

  const job = await state.queue.get(portableSyncJobId());
  if (job && ['pending', 'processing'].includes(job.status)) return;

  if (job && now.getTime() - Date.parse(job.updated_at) < PORTABLE_SYNC_INTERVAL_MS) return;

  await requestPortableSync(state);
}
