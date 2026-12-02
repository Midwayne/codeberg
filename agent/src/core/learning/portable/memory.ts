import type { Generator } from '../../types.js';
import { portableActive, type LearningSettings } from '../preferences.js';
import type { ProfileStore } from '../profile/store.js';
import type { DurableJobQueue } from '../queue.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact, KnowledgeJob } from '../types.js';
import { backlog, markSkipped, pruneSkipped, staleProcedures } from './backlog.js';
import { batchSignature, portableBackfillJobId } from './jobs.js';
import { formatPortableMemory } from './load.js';
import { assemblePack } from './pack.js';
import { procedureContent } from './procedure.js';
import { BACKFILL_BATCH, rewriteFindings } from './rewrite.js';
import { portableSources, sourceInfo } from './sources.js';
import { PortableStore } from './store.js';
import type { PortableEntry, PortableMemoryPack } from './types.js';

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
   * Assemble from saved entries and, while sharing is active, write the pack
   * files. Reads and writes under the folder lock; makes no model calls.
   */
  build(): Promise<PortableMemoryPack> {
    return this.files.locked(async () => {
      const [sources, entries, notes, skipped] = await Promise.all([
        portableSources(this.store, this.settings()),
        this.files.list(),
        this.profile.list(),
        this.files.skipped(),
      ]);

      const pack = assemblePack(sources, entries, notes, this.settings(), skipped);

      if (portableActive(this.settings()))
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

    const skipped = await this.skipFailedBatch(queue, sources, entries);

    if (backlog(sources, entries, skipped).length) await queue.enqueuePortableBackfill();

    return this.build();
  }

  /** One model call for the next batch. */
  async backfill(generator: Generator, job: KnowledgeJob): Promise<void> {
    const sources = await portableSources(this.store, this.settings());
    const skipped = await this.files.skipped();
    const todo = backlog(sources, await this.files.list(), skipped);
    const batch = todo.slice(0, BACKFILL_BATCH);

    if (batch.length) {
      job.source_revision = batchSignature(batch);
      const { entries, rejected } = await rewriteFindings(this.store, generator, batch, job.job_id);

      for (const entry of entries) await this.files.put(entry);

      await this.files.setSkipped(markSkipped(skipped, rejected));
    }

    await this.build();
  }

  /** Whether findings still wait for a backfill batch; the worker queues the next one after completing. */
  async hasBacklog(): Promise<boolean> {
    const sources = await portableSources(this.store, this.settings());

    return backlog(sources, await this.files.list(), await this.files.skipped()).length > 0;
  }

  /**
   * A batch that failed for good is set aside until its findings change, so the
   * rest of the backlog keeps moving.
   */
  private async skipFailedBatch(
    queue: DurableJobQueue,
    sources: KnowledgeArtifact[],
    entries: PortableEntry[],
  ): Promise<Record<string, string>> {
    const skipped = await this.files.skipped();
    const batch = backlog(sources, entries, skipped).slice(0, BACKFILL_BATCH);
    const job = await queue.get(portableBackfillJobId());

    if (!batch.length || job?.status !== 'failed' || job.source_revision !== batchSignature(batch))
      return skipped;

    const next = markSkipped(skipped, batch);
    await this.files.setSkipped(next);

    return next;
  }

  /**
   * Delete only entries whose finding no longer exists. Stale, paused or
   * disabled findings keep their entry, so turning them back on costs no calls.
   */
  private async prune(sources: KnowledgeArtifact[]): Promise<PortableEntry[]> {
    const stored = await this.store.knowledgeArtifacts();
    const existing = new Set([...stored, ...sources].map((artifact) => artifact.id));
    const entries = await this.files.list();

    for (const entry of entries)
      if (!existing.has(entry.source.artifact_id))
        await this.files.remove(entry.source.artifact_id);

    await this.files.setSkipped(pruneSkipped(await this.files.skipped(), existing));

    return entries.filter((entry) => existing.has(entry.source.artifact_id));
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
