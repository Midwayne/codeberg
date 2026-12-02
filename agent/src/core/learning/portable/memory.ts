import type { Generator } from '../../types.js';
import type { LearningSettings } from '../preferences.js';
import type { ProfileStore } from '../profile/store.js';
import type { DurableJobQueue } from '../queue.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact, KnowledgeJob } from '../types.js';
import { backlog, pruneSkipped, staleProcedures } from './backlog.js';
import { batchSignature, portableBackfillJobId } from './jobs.js';
import { formatPortableMemory } from './load.js';
import { assemblePack } from './pack.js';
import { procedureContent } from './procedure.js';
import { BACKFILL_BATCH, rewriteFindings } from './rewrite.js';
import { portableSources, sourceInfo } from './sources.js';
import { PortableStore } from './store.js';
import type { PortableMemoryPack } from './types.js';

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

  /** Assemble from saved entries and write the pack files; makes no model calls. */
  async build(): Promise<PortableMemoryPack> {
    const [sources, entries, notes] = await Promise.all([
      portableSources(this.store, this.settings()),
      this.files.list(),
      this.profile.list(),
    ]);

    const pack = assemblePack(sources, entries, notes, this.settings());

    await this.files.writePack(
      formatPortableMemory(pack, 'markdown'),
      formatPortableMemory(pack, 'json'),
    );

    return pack;
  }

  /** No model calls: prune, convert procedures, and queue a backfill when findings lack a rewrite. */
  async sync(queue: DurableJobQueue): Promise<PortableMemoryPack> {
    const sources = await portableSources(this.store, this.settings());
    const entries = await this.prune(sources);

    for (const artifact of staleProcedures(sources, entries))
      await this.files.put(this.procedureEntry(artifact));

    const todo = backlog(sources, entries, await this.files.skipped());

    if (todo.length) {
      const job = await queue.get(portableBackfillJobId());
      const retryBlocked =
        job?.status === 'failed' &&
        job.source_revision === batchSignature(todo.slice(0, BACKFILL_BATCH));

      if (!retryBlocked) await queue.enqueuePortableBackfill();
    }

    return this.build();
  }

  /** One model call for the next batch; requeues itself while older findings remain. */
  async backfill(generator: Generator, queue: DurableJobQueue, job: KnowledgeJob): Promise<void> {
    const sources = await portableSources(this.store, this.settings());
    const skipped = await this.files.skipped();
    const todo = backlog(sources, await this.files.list(), skipped);
    const batch = todo.slice(0, BACKFILL_BATCH);

    if (batch.length) {
      job.source_revision = batchSignature(batch);
      const { entries, rejected } = await rewriteFindings(this.store, generator, batch, job.job_id);

      for (const entry of entries) await this.files.put(entry);

      for (const artifact of rejected) skipped[artifact.id] = sourceInfo(artifact).fingerprint;
      await this.files.setSkipped(skipped);
    }

    await this.build();

    if (todo.length > batch.length) await queue.enqueuePortableBackfill();
  }

  private async prune(sources: KnowledgeArtifact[]) {
    const ids = new Set(sources.map((artifact) => artifact.id));
    const entries = await this.files.list();

    for (const entry of entries)
      if (!ids.has(entry.source.artifact_id)) await this.files.remove(entry.source.artifact_id);

    await this.files.setSkipped(pruneSkipped(await this.files.skipped(), sources));

    return entries.filter((entry) => ids.has(entry.source.artifact_id));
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
