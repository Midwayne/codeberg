import type { Generator } from '../../types.js';
import type { LearningSettings } from '../preferences.js';
import type { ProfileStore } from '../profile/store.js';
import type { DurableJobQueue } from '../queue.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeJob } from '../types.js';
import { formatPortableMemory } from './load.js';
import { assemblePack } from './pack.js';
import { rewriteFinding } from './rewrite.js';
import { fingerprint, portableSources } from './sources.js';
import { portableRewriteJobId } from './jobs.js';
import { PortableStore } from './store.js';
import type { PortableMemoryPack } from './types.js';

/** Keeps the portable pack in step with knowledge as learning jobs run. */
export class PortableMemory {
  readonly files: PortableStore;

  constructor(
    private readonly store: LearningStore,
    private readonly profile: ProfileStore,
    private readonly settings: () => LearningSettings,
  ) {
    this.files = new PortableStore(store.root);
  }

  /** Assemble from saved rewrites and write the pack files; makes no model calls. */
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

  /** Drop rewrites of findings that are gone, queue rewrites for new or changed ones, then rebuild. */
  async sync(queue: DurableJobQueue): Promise<PortableMemoryPack> {
    const [sources, entries] = await Promise.all([
      portableSources(this.store, this.settings()),
      this.files.list(),
    ]);

    const current = new Map(sources.map((artifact) => [artifact.id, fingerprint(artifact)]));

    for (const entry of entries)
      if (!current.has(entry.source.artifact_id)) await this.files.remove(entry.source.artifact_id);

    const written = new Map(
      entries.map((entry) => [entry.source.artifact_id, entry.source.fingerprint]),
    );

    for (const [id, print] of current) {
      if (written.get(id) === print) continue;

      const job = await queue.get(portableRewriteJobId(id));
      // A rewrite that failed for good on this version waits for the finding to change.
      if (job?.status === 'failed' && job.source_revision === print) continue;

      await queue.enqueuePortableRewrite(id);
    }

    return this.build();
  }

  /** Rewrite one finding if it is still current and changed since its last rewrite. */
  async rewrite(generator: Generator, job: KnowledgeJob): Promise<void> {
    const artifactId = job.interaction_id;
    const artifact = (await portableSources(this.store, this.settings())).find(
      (a) => a.id === artifactId,
    );

    if (!artifact) {
      await this.files.remove(artifactId);
      return;
    }

    job.source_revision = fingerprint(artifact);
    const existing = (await this.files.list()).find(
      (entry) => entry.source.artifact_id === artifactId,
    );

    if (existing?.source.fingerprint !== job.source_revision)
      await this.files.put(await rewriteFinding(this.store, generator, artifact, job.job_id));

    await this.build();
  }
}
