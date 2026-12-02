import { statSync } from 'node:fs';
import { readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { artifactFingerprint } from './revision.js';

import { ifMissing, writeAtomic, writeJsonImmutable } from '../../fs.js';
import { readJsonFile } from '../json-file.js';
import type { LearningStore } from '../store.js';
import type { DreamingDecision, DreamingReport } from './types.js';
import { conflict, notFound } from '../../http-error.js';

/** Immutable proposals and decision revisions; publication uses an atomic create, not a lock lease. */
export class DreamingReports {
  private readonly dir: string;

  constructor(root: string) {
    this.dir = join(root, 'dreaming');
  }

  private get revisionPath(): string {
    return join(this.dir, '.revision');
  }

  /** Changes whenever any process decides a report; chats compare it to rebuild their prompt. */
  revision(): number {
    try {
      return Math.floor(statSync(this.revisionPath).mtimeMs);
    } catch {
      return 0;
    }
  }

  private checkId(id: string): void {
    if (!/^dream-[a-z0-9-]{1,70}$/.test(id)) throw new Error('invalid dreaming report id');
  }

  async save(report: DreamingReport): Promise<DreamingReport> {
    this.checkId(report.id);
    await writeJsonImmutable(join(this.dir, `${report.id}.json`), report);

    return (await this.get(report.id))!;
  }

  /** A corrupt report reads as missing, so knowledge recall and chats keep working. */
  async get(id: string): Promise<DreamingReport | undefined> {
    this.checkId(id);
    const read = await readJsonFile(join(this.dir, `${id}.json`));
    if (!read || read.corrupt) return undefined;

    const receipt = await this.latestReceipt(id);

    return { ...(read.value as DreamingReport), ...receipt };
  }

  /** The newest readable decision; a corrupt one falls back to the decision before it. */
  private async latestReceipt(id: string) {
    const revisions = (await readdir(join(this.dir, id)).catch(ifMissing([])))
      .filter((file) => /^\d{8}\.json$/.test(file))
      .sort()
      .reverse();

    for (const file of revisions) {
      const read = await readJsonFile(join(this.dir, id, file));
      if (read && !read.corrupt) return read.value as Pick<DreamingReport, 'status' | 'decisions'>;
    }

    return undefined;
  }

  async list(): Promise<DreamingReport[]> {
    const files = await readdir(this.dir).catch(ifMissing([]));

    const reports = await Promise.all(
      files
        .filter((file) => /^dream-[a-z0-9-]{1,70}\.json$/.test(file))
        .map((file) => this.get(file.slice(0, -5))),
    );

    return reports
      .filter((report): report is DreamingReport => Boolean(report))
      .sort((a, b) => b.created_at.localeCompare(a.created_at) || b.id.localeCompare(a.id));
  }

  async decide(
    id: string,
    action: DreamingDecision,
    store: LearningStore,
  ): Promise<DreamingReport> {
    const report = await this.get(id);
    if (!report) throw notFound('dreaming report not found');

    if (action === 'undo' ? report.status !== 'applied' : report.status !== 'proposed') {
      throw conflict('dreaming report already decided');
    }

    if (action === 'apply') {
      if (!report.changes.length) throw conflict('dreaming report has no changes');

      const freshIds = new Set(
        (await store.currentKnowledgeArtifacts()).map((artifact) => artifact.id),
      );
      const current = new Map(
        (await store.projectedKnowledgeArtifacts())
          .filter((artifact) => freshIds.has(artifact.id))
          .map((artifact) => [artifact.id, artifact]),
      );

      if (
        !report.changes.every(
          ({ before }) =>
            current.has(before.id) &&
            artifactFingerprint(current.get(before.id)!) === artifactFingerprint(before),
        )
      ) {
        throw conflict('stale dreaming report; generate a new report against current knowledge');
      }
    }

    const decisions = [...report.decisions, { action, timestamp: new Date().toISOString() }];
    const status = action === 'apply' ? 'applied' : action === 'undo' ? 'undone' : 'dismissed';
    const published = await writeJsonImmutable(
      join(this.dir, id, `${String(decisions.length).padStart(8, '0')}.json`),
      { status, decisions },
    );

    if (!published) throw conflict('dreaming decision already changed; refresh the report');

    // Tells every process, including a running app after a CLI decision, that knowledge changed.
    await writeAtomic(this.revisionPath, `${Date.now()}\n`);

    return { ...report, status, decisions };
  }
}
