import { readdir, unlink } from 'node:fs/promises';
import { join } from 'node:path';
import type { KnowledgeJob } from '../types.js';
import {
  isOutage,
  isProcessAlive,
  isTransientFailure,
  MAX_ATTEMPTS,
  MAX_RETRY_CYCLES,
  OUTAGE_COOLDOWN_MS,
} from './policy.js';
import type { DurableJobQueueState } from './state.js';
import { list, path, transition } from './storage.js';
import { isMissing } from '../../fs.js';

export async function recoverExpired(state: DurableJobQueueState): Promise<number> {
  let recovered = 0;
  for (const job of await list(state, 'processing')) {
    if (job.lease_expires_at && Date.parse(job.lease_expires_at) > state.now().getTime()) continue;

    await transition(state, job.job_id, 'processing', expiredState(job), expired(state, job));
    recovered++;
  }

  return recovered;
}

/**
 * Interrupted runs count as attempts, so a job that keeps crashing the process
 * stops, and an exhausted one is recorded as a crash, never retried as an
 * outage. A run-again request made before the crash is new work and still runs.
 */
function expiredState(job: KnowledgeJob): 'pending' | 'failed' {
  return job.attempt_count >= MAX_ATTEMPTS && !job.rerun_requested ? 'failed' : 'pending';
}

function expired(state: DurableJobQueueState, job: KnowledgeJob): KnowledgeJob {
  const status = expiredState(job);
  const rerun = Boolean(job.rerun_requested);
  const timestamp = state.now().toISOString();

  return {
    ...job,
    status,
    updated_at: timestamp,
    last_error: 'worker lease expired',
    // A pending re-run of an outage keeps its category; an exhausted job is a crash.
    last_error_category:
      status === 'pending' && isOutage(job.last_error_category)
        ? job.last_error_category
        : 'PROCESS_CRASH',
    ...(rerun ? { attempt_count: 0, rerun_requested: undefined } : {}),
    next_attempt_at: status === 'failed' ? undefined : timestamp,
    lease_expires_at: undefined,
  };
}

export async function reconcileStates(state: DurableJobQueueState): Promise<void> {
  const statuses = ['processing', 'pending', 'failed', 'completed'] as const;
  await removeAbandonedWrites(state, statuses);

  const byId = new Map<string, KnowledgeJob[]>();
  for (const status of statuses) {
    for (const job of await list(state, status)) {
      byId.set(job.job_id, [...(byId.get(job.job_id) ?? []), job]);
    }
  }

  for (const [id, jobs] of byId) {
    if (jobs.length < 2) continue;

    const winner = jobs.sort(
      (a, b) =>
        Date.parse(b.updated_at) - Date.parse(a.updated_at) ||
        statuses.indexOf(b.status) - statuses.indexOf(a.status),
    )[0];

    for (const job of jobs) {
      if (job === winner) continue;

      try {
        await unlink(path(state, job.status, id));
      } catch (error) {
        if (!isMissing(error)) throw error;
        // Another worker may already have removed the duplicate state.
      }
    }
  }
}

/**
 * A job that failed for a temporary reason outside it (network, rate limit,
 * model provider unavailable; see `isOutage`) is not lost: once a cool-down
 * has passed it runs again with fresh attempts. Model errors, invalid replies,
 * unreadable repositories, crashes, and permanent failures stay failed.
 */
export async function recoverAfterOutage(state: DurableJobQueueState): Promise<number> {
  let recovered = 0;

  for (const job of await list(state, 'failed')) {
    const cycles = job.retry_cycles ?? 0;
    const cooldown = OUTAGE_COOLDOWN_MS * 2 ** cycles;

    if (!outageFailure(job) || cycles >= MAX_RETRY_CYCLES) continue;

    if (state.now().getTime() - Date.parse(job.updated_at) < cooldown) continue;

    const timestamp = state.now().toISOString();
    await transition(state, job.job_id, 'failed', 'pending', {
      ...job,
      status: 'pending',
      updated_at: timestamp,
      attempt_count: 0,
      retry_cycles: cycles + 1,
      next_attempt_at: timestamp,
      lease_expires_at: undefined,
    });
    recovered++;
  }

  return recovered;
}

function outageFailure(job: KnowledgeJob): boolean {
  return job.attempt_count >= MAX_ATTEMPTS && isOutage(job.last_error_category);
}

export async function recoverRetryableFailures(state: DurableJobQueueState): Promise<number> {
  let recovered = 0;
  for (const job of await list(state, 'failed')) {
    if (
      !job.last_error_category ||
      !isTransientFailure(job.last_error_category) ||
      job.attempt_count >= MAX_ATTEMPTS
    ) {
      continue;
    }

    const timestamp = state.now().toISOString();
    const next: KnowledgeJob = {
      ...job,
      status: 'pending',
      updated_at: timestamp,
      next_attempt_at: timestamp,
      lease_expires_at: undefined,
    };

    await transition(state, job.job_id, 'failed', 'pending', next);
    recovered++;
  }

  return recovered;
}

async function removeAbandonedWrites(
  state: DurableJobQueueState,
  statuses: readonly KnowledgeJob['status'][],
): Promise<void> {
  for (const status of statuses) {
    const dir = join(state.root, 'jobs', status);
    let files: string[];
    try {
      files = await readdir(dir);
    } catch (error) {
      if (isMissing(error)) continue;

      throw error;
    }

    for (const file of files) {
      const match = /^job-[a-f\d]+\.json\.(\d+)\.[a-f\d-]+\.tmp$/.exec(file);
      if (!match || isProcessAlive(Number(match[1]))) continue;

      try {
        await unlink(join(dir, file));
      } catch (error) {
        if (!isMissing(error)) throw error;
      }
    }
  }
}
