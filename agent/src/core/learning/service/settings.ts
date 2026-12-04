import { writeModuleLog } from '../../module-log.js';
import { isDailyDreaming } from '../dreaming/scheduler.js';
import { codebaseLearningsActive, portableActive, type LearningSettings } from '../preferences.js';
import { requestPortableSync, withdrawPortablePack } from './portable.js';
import { syncWatcher, wakeWorker, WATCHER_PROBLEM } from './background.js';
import { scheduleDreaming } from './dreaming-schedule.js';
import { refreshEvaluations } from './evaluations.js';
import type { KnowledgeJob } from '../types.js';
import { reconcileJobs } from './reconciliation.js';
import { refreshKnowledge } from './refresh.js';
import type { LearningServiceState } from './state.js';

export async function getSettings(state: LearningServiceState): Promise<LearningSettings> {
  state.preferences = await state.settingsStore.current();

  return state.settings;
}

export async function updateSettings(
  state: LearningServiceState,
  patch: unknown,
): Promise<LearningSettings> {
  state.preferences = await state.settingsStore.update(patch);
  state.settingsRevision++;

  // First, and even before startup: opting out must take effect. A failure is
  // logged; the settings are already saved and the next startup withdraws again.
  await withdrawPortablePack(state).catch((error: unknown) => {
    writeModuleLog('learning-agent', 'portable_withdraw_failed', { error: String(error) });
  });

  if (state.initialized) {
    // Each step on its own: a failing source refresh must not skip the rest.
    for (const step of reconcileSteps(state)) await step().catch(logReconcileFailure);

    wakeWorker(state);
  }

  return state.settings;
}

function reconcileSteps(state: LearningServiceState): (() => Promise<unknown>)[] {
  return [
    () => followWatcher(state),
    () => reconcileJobs(state),
    () => scheduleDreaming(state),
    () => requestPortableSync(state),
    () => refreshEvaluations(state),
    () => followCodebase(state),
  ];
}

async function followWatcher(state: LearningServiceState): Promise<void> {
  if (!state.knowledgeEnabled || !state.preferences.knowledgeRefresh) {
    state.sourceWatcher.stop();
    // Nothing is watched now, so an earlier watcher failure no longer applies.
    state.problems.delete(WATCHER_PROBLEM);
    return;
  }

  state.sourceWatcher.resume();
  await refreshKnowledge(state);
  await syncWatcher(state);
}

/** Opting out stops a study already running, so it spends no more learning-model tokens. */
async function followCodebase(state: LearningServiceState): Promise<void> {
  if (!codebaseLearningsActive(state.preferences)) {
    // Opting out takes effect at once; the stopped study winds down in the background.
    void state.codebase.stop();
    return;
  }

  await state.codebase.scheduleIfDue();
}

function logReconcileFailure(error: unknown): void {
  writeModuleLog('learning-agent', 'settings_reconcile_failed', { error: String(error) });
}

export function jobEnabled(
  state: LearningServiceState,
  job: {
    type: KnowledgeJob['type'];
    source_refresh?: boolean;
    interaction_id?: string;
  },
): boolean {
  if (job.type === 'evaluate_output') return Boolean(state.evaluations?.enabled());

  if (job.type === 'extract_profile') return state.profileCaptureEnabled;

  if (job.type === 'sync_portable') return state.packWriter && portableActive(state.preferences);

  if (job.type === 'rewrite_portable')
    return (
      state.packWriter &&
      state.hasGenerator &&
      portableActive(state.preferences) &&
      state.preferences.knowledge
    );

  if (job.type === 'consolidate_knowledge')
    return (
      state.knowledgeEnabled &&
      (!isDailyDreaming(job.interaction_id ?? '') || state.preferences.dreaming)
    );

  return job.type === 'extract_knowledge'
    ? state.knowledgeEnabled &&
        (job.source_refresh
          ? state.preferences.knowledgeRefresh
          : state.preferences.knowledgeCapture)
    : state.datasetEnabled;
}
