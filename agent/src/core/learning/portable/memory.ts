import type { Generator } from '../../types.js';
import { portableActive, type LearningSettings } from '../preferences.js';
import type { ProfileStore } from '../profile/store.js';
import type { DurableJobQueue } from '../queue.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact, KnowledgeJob } from '../types.js';
import { backfillBlocked, batchSignature } from './jobs.js';
import { backlog, markSkipped, pruneSkipped, staleProcedures } from './backlog.js';
import { writeModuleLog } from '../../module-log.js';
import { invalidResponse } from '../failure.js';
import { classifyFailure } from '../queue.js';
import { isOutage } from '../queue/policy.js';
import { formatPortableMemory } from './load.js';
import { assemblePack } from './pack.js';
import { procedureEntry } from './procedure.js';
import { BACKFILL_BATCH, rewriteFindings } from './rewrite.js';
import { portableSources } from './sources.js';
import { PortableStore } from './store.js';
import type { PortableEntry, PortableMemoryPack } from './types.js';

/** Findings already checked against the code, and the settings they were checked under. */
type Scan = { settings: LearningSettings; sources: KnowledgeArtifact[] };

/**
 * Keeps the portable pack in step with knowledge. New findings arrive already
 * rewritten by the extraction call; this ports procedures, removes what is
 * gone, and backfills older findings in batches.
 */
export class PortableMemory {
  readonly files: PortableStore;

  constructor(
    private readonly store: LearningStore,
    private readonly profile: ProfileStore,
    private readonly settings: () => LearningSettings,
  ) {
    this.files = new PortableStore(store.root);
  }

  /**
   * Read-only: the pack as it would be published now. A scan made moments ago
   * under the same settings is reused instead of checking every finding again.
   */
  async assemble(settings = this.settings(), scan?: Scan): Promise<PortableMemoryPack> {
    const reuse = scan && JSON.stringify(scan.settings) === JSON.stringify(settings);

    const [sources, entries, notes, skipped] = await Promise.all([
      reuse ? scan.sources : portableSources(this.store, settings),
      this.files.list(),
      this.profile.list(),
      this.files.skipped(),
    ]);

    return assemblePack(sources, entries, notes, settings, skipped);
  }

  /**
   * Assemble and, while sharing is active, write the pack files. The slow part
   * runs outside the lock; the write is skipped if a newer build or a
   * withdrawal came after this one started, so older state never wins.
   */
  async build(scan?: Scan): Promise<PortableMemoryPack> {
    const build = this.files.startBuild();
    const pack = await this.assemble(this.settings(), scan);

    await this.files.publish(
      build,
      formatPortableMemory(pack, 'markdown'),
      formatPortableMemory(pack, 'json'),
      () => portableActive(this.settings()),
    );

    return pack;
  }

  /** No model calls: prune, convert procedures, and queue a backfill when findings lack a rewrite. */
  async sync(queue: DurableJobQueue): Promise<PortableMemoryPack> {
    const settings = this.settings();
    const sources = await portableSources(this.store, settings);
    const entries = await this.prune(sources);

    for (const artifact of staleProcedures(sources, entries))
      await this.files.put(procedureEntry(artifact));

    const todo = backlog(sources, entries, await this.files.skipped());
    if (todo.length && !(await backfillBlocked(queue, todo))) await queue.enqueuePortableBackfill();

    return this.build({ settings, sources });
  }

  /** One model call for the next batch. Returns whether findings still wait for another. */
  async backfill(generator: Generator, job: KnowledgeJob): Promise<boolean> {
    const settings = this.settings();
    const sources = await portableSources(this.store, settings);
    const skipped = await this.files.skipped();
    const todo = backlog(sources, await this.files.list(), skipped);
    const batch = todo.slice(0, BACKFILL_BATCH);

    if (batch.length) {
      job.source_revision = batchSignature(batch);
      const { entries, rejected } = await this.rewriteBatch(generator, job, batch);

      // Saved first, outside the lock: each entry is its own atomic file, so a paid
      // reply is never lost to another process holding the pack lock.
      for (const entry of entries) await this.files.put(entry);

      if (rejected.length) await this.markRejected(rejected);
    }

    // A fresh scan: knowledge may have changed during the model call. Its count of
    // waiting findings decides the next batch, so no further scan is needed.
    return (await this.build()).pending > 0;
  }

  /**
   * Only an outage fails the job; the queue retries it with backoff and after
   * the outage. Any other failure (an unusable reply, a prompt the provider
   * refuses) is this batch's own problem: after a second try, or at once if it
   * is permanent, the batch is set aside until its findings change, so the rest
   * of the backlog keeps moving and nothing is paid for twice.
   */
  private async rewriteBatch(generator: Generator, job: KnowledgeJob, batch: KnowledgeArtifact[]) {
    try {
      return await rewriteFindings(this.store, generator, batch, job.job_id);
    } catch (error) {
      const category = classifyFailure(error);
      if (isOutage(category)) throw error;

      // Set aside on a permanent error, or on the second unusable reply in a row.
      // The first is recorded as INVALID_RESPONSE, so an earlier outage, crash or
      // disk error on this job never counts as a try.
      if (category !== 'PERMANENT_ERROR' && job.last_error_category !== 'INVALID_RESPONSE')
        throw invalidResponse(`batch reply unusable: ${withoutCategory(error)}`);

      writeModuleLog('learning-agent', 'portable_batch_set_aside', { error: String(error) });

      return { entries: [], rejected: batch };
    }
  }

  /**
   * Re-read under the lock, so marks a sync wrote during the model call are kept.
   * A failure fails the job: otherwise the next batch would resend, and pay for,
   * the same findings. The rewrites already saved are kept either way.
   */
  private async markRejected(rejected: KnowledgeArtifact[]): Promise<void> {
    await this.files.locked(async () =>
      this.files.setSkipped(markSkipped(await this.files.skipped(), rejected)),
    );
  }

  /**
   * Delete only entries whose finding no longer exists. Stale, paused or
   * disabled findings keep their entry, so turning them back on costs no calls.
   */
  private async prune(sources: KnowledgeArtifact[]): Promise<PortableEntry[]> {
    const stored = await this.store.knowledgeArtifacts();
    const existing = new Set([...stored, ...sources].map((artifact) => artifact.id));

    return this.files.locked(async () => {
      const entries = await this.files.list();

      for (const entry of entries)
        if (!existing.has(entry.source.artifact_id))
          await this.files.remove(entry.source.artifact_id);

      await this.files.setSkipped(pruneSkipped(await this.files.skipped(), existing));

      return entries.filter((entry) => existing.has(entry.source.artifact_id));
    });
  }
}

/** An error's text without a leading `CATEGORY: ` that a re-wrap would repeat. */
function withoutCategory(error: unknown): string {
  return String(error instanceof Error ? error.message : error).replace(/^[A-Z_]+: /, '');
}
