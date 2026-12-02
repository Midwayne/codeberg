import type { Generator } from '../../types.js';
import { portableActive, type LearningSettings } from '../preferences.js';
import type { ProfileStore } from '../profile/store.js';
import type { DurableJobQueue } from '../queue.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact, KnowledgeJob } from '../types.js';
import { backlog, markSkipped, pruneSkipped, staleProcedures } from './backlog.js';
import { LearningFailure } from '../failure.js';
import { formatPortableMemory } from './load.js';
import { assemblePack } from './pack.js';
import { procedureContent } from './procedure.js';
import { BACKFILL_BATCH, rewriteFindings } from './rewrite.js';
import { portableSources, sourceInfo } from './sources.js';
import { PortableStore } from './store.js';
import type { PortableEntry, PortableMemoryPack } from './types.js';

/** Tries before a batch whose replies are unusable is set aside. */
const CONTENT_ATTEMPTS = 2;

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
    /** Another process, such as the CLI, re-reads saved settings once it holds the lock. */
    private readonly reload?: () => Promise<LearningSettings>,
  ) {
    this.files = new PortableStore(store.root);
  }

  /** Read-only: the pack as it would be published now. Writes nothing. */
  async assemble(settings = this.settings()): Promise<PortableMemoryPack> {
    const [sources, entries, notes, skipped] = await Promise.all([
      portableSources(this.store, settings),
      this.files.list(),
      this.profile.list(),
      this.files.skipped(),
    ]);

    return assemblePack(sources, entries, notes, settings, skipped);
  }

  /**
   * Assemble and, while sharing is active, write the pack files. Reads and
   * writes under the folder lock, so a newer state is never overwritten.
   */
  build(): Promise<PortableMemoryPack> {
    return this.files.locked(async () => {
      const settings = this.reload ? await this.reload() : this.settings();
      const pack = await this.assemble(settings);

      if (portableActive(settings))
        await this.files.writePack(
          formatPortableMemory(pack, 'markdown'),
          formatPortableMemory(pack, 'json'),
        );

      return pack;
    });
  }

  /** No model calls: prune, convert procedures, and queue a backfill when findings lack a rewrite. */
  async sync(queue: DurableJobQueue): Promise<PortableMemoryPack> {
    const sources = await portableSources(this.store, this.settings());
    const entries = await this.prune(sources);

    for (const artifact of staleProcedures(sources, entries))
      await this.files.put(this.procedureEntry(artifact));

    // A backfill that failed for an outage or a bad key is simply queued again here.
    if (backlog(sources, entries, await this.files.skipped()).length)
      await queue.enqueuePortableBackfill();

    return this.build();
  }

  /** One model call for the next batch. */
  async backfill(generator: Generator, job: KnowledgeJob): Promise<void> {
    const sources = await portableSources(this.store, this.settings());
    const skipped = await this.files.skipped();
    const todo = backlog(sources, await this.files.list(), skipped);
    const batch = todo.slice(0, BACKFILL_BATCH);

    if (batch.length) {
      const { entries, rejected } = await this.rewriteBatch(generator, job, batch);

      // The model call can take a while: re-read the skip list under the lock so
      // changes made meanwhile by a sync are kept.
      await this.files.locked(async () => {
        for (const entry of entries) await this.files.put(entry);

        await this.files.setSkipped(markSkipped(await this.files.skipped(), rejected));
      });
    }

    await this.build();
  }

  /**
   * A reply that is unusable again on retry is the batch's own fault, such as
   * output too long for the model: set those findings aside so the rest keep
   * moving. Outages and auth errors fail the job instead, and are retried.
   */
  private async rewriteBatch(generator: Generator, job: KnowledgeJob, batch: KnowledgeArtifact[]) {
    try {
      return await rewriteFindings(this.store, generator, batch, job.job_id);
    } catch (error) {
      const unusable = error instanceof LearningFailure && error.category === 'INVALID_RESPONSE';
      if (!unusable || job.attempt_count < CONTENT_ATTEMPTS) throw error;

      return { entries: [], rejected: batch };
    }
  }

  /** Whether findings still wait for a backfill batch; the worker queues the next one after completing. */
  async hasBacklog(): Promise<boolean> {
    const sources = await portableSources(this.store, this.settings());

    return backlog(sources, await this.files.list(), await this.files.skipped()).length > 0;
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

  private procedureEntry(artifact: KnowledgeArtifact) {
    return {
      schema_version: 1 as const,
      ...procedureContent(artifact),
      source: sourceInfo(artifact),
      written_at: new Date().toISOString(),
    };
  }
}
