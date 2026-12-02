import { enqueue, enqueueDataset, enqueueDreaming, enqueueKnowledge } from './queue/enqueue.js';
import { claim, complete, fail, release } from './queue/execution.js';
import { DEFAULT_LEASE_MS, isTransientFailure } from './queue/policy.js';
import {
  reconcileStates,
  recoverAfterOutage,
  recoverExpired,
  recoverRetryableFailures,
} from './queue/recovery.js';
import { counts, nextDueAt } from './queue/scheduling.js';
import { DurableJobQueueState } from './queue/state.js';
import { get, list } from './queue/storage.js';
import { PORTABLE_BACKFILL_ID, PORTABLE_SYNC_ID } from './portable/jobs.js';
import type { FailureCategory, JobStatus, KnowledgeJob } from './types.js';

export class DurableJobQueue {
  private readonly state: DurableJobQueueState;

  constructor(root: string, now: () => Date = () => new Date(), leaseMs = DEFAULT_LEASE_MS) {
    this.state = new DurableJobQueueState(root, now, leaseMs);
  }

  get root(): string {
    return this.state.root;
  }

  enqueueKnowledge(
    interactionId: string,
    options: { requeueCompleted?: boolean; sourceRefresh?: boolean } = {},
  ): Promise<KnowledgeJob> {
    return this.state.exclusive(() => enqueueKnowledge(this.state, interactionId, options));
  }

  enqueueDataset(
    interactionId: string,
    options: { requeueCompleted?: boolean; sourceRefresh?: boolean } = {},
  ): Promise<KnowledgeJob> {
    return this.state.exclusive(() => enqueueDataset(this.state, interactionId, options));
  }

  enqueueDreaming(runId: string): Promise<KnowledgeJob> {
    return this.state.exclusive(() => enqueueDreaming(this.state, runId));
  }

  /** Profile jobs rerun whenever the interaction gets a new rating reason. */
  enqueueProfile(interactionId: string): Promise<KnowledgeJob> {
    return this.state.exclusive(() =>
      enqueue(this.state, 'extract_profile', interactionId, { requeueCompleted: true }),
    );
  }

  /** One sync job, requeued whenever knowledge may have changed; it makes no model calls. */
  enqueuePortableSync(): Promise<KnowledgeJob> {
    return this.state.exclusive(() =>
      enqueue(this.state, 'sync_portable', PORTABLE_SYNC_ID, { requeueCompleted: true }),
    );
  }

  /** One backfill job ports existing findings a batch at a time, requeueing itself until done. */
  enqueuePortableBackfill(): Promise<KnowledgeJob> {
    return this.state.exclusive(() =>
      enqueue(this.state, 'rewrite_portable', PORTABLE_BACKFILL_ID, {
        requeueCompleted: true,
      }),
    );
  }

  enqueueEvaluation(
    runId: string,
    options: { requeueCompleted?: boolean } = {},
  ): Promise<KnowledgeJob> {
    return this.state.exclusive(() => enqueue(this.state, 'evaluate_output', runId, options));
  }

  recoverExpired(): Promise<number> {
    return this.state.exclusive(() => recoverExpired(this.state));
  }

  /** Earliest pending retry or abandoned lease, including a claim with no lease. */
  nextDueAt(
    type?: KnowledgeJob['type'],
    enabled: (job: KnowledgeJob) => boolean = () => true,
  ): Promise<number | undefined> {
    return nextDueAt(this.state, type, enabled);
  }

  /** Reconcile a crash between writing the new state and deleting the old file. */
  reconcileStates(): Promise<void> {
    return this.state.exclusive(() => reconcileStates(this.state));
  }

  /** Retry jobs that used up their attempts during an outage, after a growing cool-down. */
  recoverAfterOutage(): Promise<number> {
    return this.state.exclusive(() => recoverAfterOutage(this.state));
  }

  /** Migrates retryable jobs failed by older one-shot queue policies back to pending. */
  recoverRetryableFailures(): Promise<number> {
    return this.state.exclusive(() => recoverRetryableFailures(this.state));
  }

  claim(
    type?: KnowledgeJob['type'],
    enabled: (job: KnowledgeJob) => boolean = () => true,
  ): Promise<KnowledgeJob | undefined> {
    return this.state.exclusive(() => claim(this.state, type, enabled));
  }

  /** Put a claimed but unexecuted job back without counting pause as a failure. */
  release(job: KnowledgeJob): Promise<void> {
    return this.state.exclusive(() => release(this.state, job));
  }

  complete(job: KnowledgeJob): Promise<void> {
    return this.state.exclusive(() => complete(this.state, job));
  }

  fail(
    job: KnowledgeJob,
    category: FailureCategory,
    error: string,
    transient = isTransientFailure(category),
  ): Promise<void> {
    return this.state.exclusive(() => fail(this.state, job, category, error, transient));
  }

  counts(): Promise<Record<JobStatus, number>> {
    return counts(this.state);
  }

  get(jobId: string): Promise<KnowledgeJob | undefined> {
    return get(this.state, jobId);
  }

  list(status: JobStatus): Promise<KnowledgeJob[]> {
    return list(this.state, status);
  }
}

export { classifyFailure } from './queue/policy.js';
