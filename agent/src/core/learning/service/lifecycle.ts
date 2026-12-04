import { mkdir, open } from 'node:fs/promises';
import { join } from 'node:path';
import { writeModuleLog } from '../../module-log.js';
import { syncWatcher, wakeWorker } from './background.js';
import { scheduleDreaming } from './dreaming-schedule.js';
import { schedulePortableSync, withdrawPortablePack } from './portable.js';
import { refreshEvaluations } from './evaluations.js';
import { reconcileJobs } from './reconciliation.js';
import { refreshKnowledge } from './refresh.js';
import { getSettings } from './settings.js';
import type { LearningServiceState } from './state.js';
import { KNOWLEDGE_CATEGORIES } from '../preferences.js';

export function initialize(state: LearningServiceState): Promise<void> {
  state.starting ??= start(state).catch((error: unknown) => {
    state.starting = undefined;
    writeModuleLog('learning-agent', 'initialization_failed', { error: String(error) });
    throw error;
  });

  return state.starting;
}

export async function start(state: LearningServiceState): Promise<void> {
  await getSettings(state);
  await ensureLayout(state);
  await state.queue.reconcileStates();
  await reconcileJobs(state);

  // Each step fails on its own: a failing source scan must not stop the rest, or startup.
  for (const step of backgroundSteps(state)) await settle(state, step);

  await withdrawPortablePack(state).catch(logFailure('portable_withdraw_failed'));
  await state.worker?.initialize();
  await syncWatcher(state).catch(logFailure('watcher_update_failed'));
  state.initialized = true;
  wakeWorker(state);
  state.refreshTimer = setInterval(() => backgroundTick(state), 2 * 60_000);
  state.refreshTimer.unref();
}

type Step = { name: string; run: () => Promise<unknown> };

/** Model-backed steps need a generator or evaluations; the portable catch-up and outage retries never do. */
function backgroundSteps(state: LearningServiceState): Step[] {
  const modelWork = state.hasGenerator || Boolean(state.evaluations);

  return [
    ...(modelWork ? [{ name: 'refresh_scan_failed', run: () => refreshKnowledge(state) }] : []),
    ...(modelWork
      ? [{ name: 'dreaming_schedule_failed', run: () => scheduleDreaming(state) }]
      : []),
    { name: 'portable_schedule_failed', run: () => schedulePortableSync(state) },
    ...(modelWork
      ? [{ name: 'evaluation_refresh_failed', run: () => refreshEvaluations(state) }]
      : []),
    { name: 'outage_recovery_failed', run: () => recoverOutages(state) },
    { name: 'codebase_study_failed', run: () => state.codebase.scheduleIfDue() },
  ];
}

async function recoverOutages(state: LearningServiceState): Promise<void> {
  if (await state.queue.recoverAfterOutage()) wakeWorker(state);
}

/** Failures are logged and listed in Saved memory until the step next succeeds. */
function settle(state: LearningServiceState, step: Step): Promise<void> {
  return step.run().then(
    () => {
      state.problems.delete(step.name);
    },
    (error: unknown) => {
      state.problems.set(step.name, String(error));
      logFailure(step.name)(error);
    },
  );
}

function logFailure(name: string) {
  return (error: unknown) => {
    console.error(`learning background step failed (${name}):`, error);
    writeModuleLog('learning-agent', name, { error: String(error) });
  };
}

function backgroundTick(state: LearningServiceState): void {
  if (state.background) return;

  state.background = (async () => {
    for (const step of backgroundSteps(state)) await settle(state, step);
  })().finally(() => {
    state.background = undefined;
  });
}

export function stop(state: LearningServiceState): void {
  state.stopping = true;
  state.stopNotes();
  if (state.refreshTimer) clearInterval(state.refreshTimer);

  state.sourceWatcher.stop();
  state.worker?.stop();
  state.codebase.stop();
}

async function ensureLayout(state: LearningServiceState): Promise<void> {
  await Promise.all([
    mkdir(join(state.store.root, 'events'), { recursive: true }),
    ...KNOWLEDGE_CATEGORIES.map((name) =>
      mkdir(join(state.store.root, 'knowledge', name), { recursive: true }),
    ),
    ...['pending', 'processing', 'completed', 'failed'].map((name) =>
      mkdir(join(state.store.root, 'jobs', name), { recursive: true }),
    ),
    mkdir(join(state.store.root, 'datasets', 'embedding'), { recursive: true }),
    ...['candidates', 'eval', 'training', 'dismissed'].map((name) =>
      mkdir(join(state.store.root, 'datasets', name), { recursive: true }),
    ),
  ]);
  try {
    const readme = await open(join(state.store.root, 'README.md'), 'wx', 0o600);
    try {
      await readme.writeFile(
        '# Codeberg learning data\n\n' +
          'events/ is the append-only source of truth. Knowledge, jobs, and datasets are derived or retryable.\n',
        'utf8',
      );
      await readme.sync();
    } finally {
      await readme.close();
    }
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'EEXIST') throw error;
  }
}
