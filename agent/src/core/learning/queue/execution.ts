import { mkdir, rename } from 'node:fs/promises';
import { join } from 'node:path';
import { writeJsonAtomic } from '../../fs.js';
import type { FailureCategory, KnowledgeJob } from '../types.js';
import { BACKOFF_MS, isTransientFailure, MAX_ATTEMPTS } from './policy.js';
import type { DurableJobQueueState } from './state.js';
import { find, list, path, transition } from './storage.js';

export async function claim(
  state: DurableJobQueueState,
  type?: KnowledgeJob['type'],
  enabled: (job: KnowledgeJob) => boolean = () => true,
): Promise<KnowledgeJob | undefined> {
  await mkdir(join(state.root, 'jobs', 'processing'), { recursive: true });
  for (const job of await list(state, 'pending')) {
    if ((type && job.type !== type) || !enabled(job)) continue;

    if (job.next_attempt_at && Date.parse(job.next_attempt_at) > state.now().getTime()) continue;

    const from = path(state, 'pending', job.job_id);
    const to = path(state, 'processing', job.job_id);
    try {
      await rename(from, to);
    } catch {
      continue;
    }

    const timestamp = state.now();
    const claimed: KnowledgeJob = {
      ...job,
      status: 'processing',
      updated_at: timestamp.toISOString(),
      attempt_count: job.attempt_count + 1,
      last_attempt_at: timestamp.toISOString(),
      lease_expires_at: new Date(timestamp.getTime() + state.leaseMs).toISOString(),
    };

    await writeJsonAtomic(to, claimed);

    return claimed;
  }

  return undefined;
}

export async function release(state: DurableJobQueueState, job: KnowledgeJob): Promise<void> {
  const current = await find(state, job.job_id);
  await transition(state, job.job_id, 'processing', 'pending', {
    ...(current ?? job),
    status: 'pending',
    updated_at: state.now().toISOString(),
    attempt_count: Math.max(0, job.attempt_count - 1),
    lease_expires_at: undefined,
    next_attempt_at: undefined,
    rerun_requested: undefined,
  });
}

/** A rerun requested while the job ran sends it straight back to pending. */
async function requeueRerun(state: DurableJobQueueState, jobId: string): Promise<boolean> {
  const current = await find(state, jobId);
  if (current?.status !== 'processing' || !current.rerun_requested) return false;

  // A rerun after a success is new work, so it starts with a clean retry count.
  await transition(state, jobId, 'processing', 'pending', {
    ...current,
    status: 'pending',
    updated_at: state.now().toISOString(),
    attempt_count: 0,
    retry_cycles: undefined,
    // New work starts clean, as an enqueue of new work does.
    last_error: undefined,
    last_error_category: undefined,
    next_attempt_at: undefined,
    lease_expires_at: undefined,
    rerun_requested: undefined,
  });

  return true;
}

export async function complete(state: DurableJobQueueState, job: KnowledgeJob): Promise<void> {
  if (await requeueRerun(state, job.job_id)) return;

  const completed: KnowledgeJob = {
    ...job,
    status: 'completed',
    updated_at: state.now().toISOString(),
    lease_expires_at: undefined,
    next_attempt_at: undefined,
    last_error: undefined,
    last_error_category: undefined,
    retry_cycles: undefined,
  };

  await transition(state, job.job_id, 'processing', 'completed', completed);
}

export async function fail(
  state: DurableJobQueueState,
  job: KnowledgeJob,
  category: FailureCategory,
  error: string,
  transient = isTransientFailure(category),
): Promise<void> {
  const permanent = !transient || job.attempt_count >= MAX_ATTEMPTS;

  // A run-again request is new work: even after a final failure it runs once more.
  // A transient failure keeps its count instead, so retries still run out and back off.
  if (permanent && (await requeueRerun(state, job.job_id))) return;

  // Values another enqueue wrote to the job file while it ran are kept.
  const current = await find(state, job.job_id);
  // A run-again request after a temporary failure runs without waiting for the
  // backoff, but keeps the count, so a failing job still runs out of attempts.
  const delay = current?.rerun_requested
    ? 0
    : BACKOFF_MS[Math.min(Math.max(job.attempt_count - 1, 0), BACKOFF_MS.length - 1)];
  const next: KnowledgeJob = {
    ...job,
    source_refresh: current?.source_refresh ?? job.source_refresh,
    status: permanent ? 'failed' : 'pending',
    updated_at: state.now().toISOString(),
    last_error: error,
    last_error_category: category,
    lease_expires_at: undefined,
    ...(permanent
      ? { next_attempt_at: undefined }
      : { next_attempt_at: new Date(state.now().getTime() + delay).toISOString() }),
  };

  await transition(state, job.job_id, 'processing', next.status, next);
}
