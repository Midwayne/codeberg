import { statSync } from 'node:fs';
import { readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { artifactFingerprint } from './revision.js';

import { ifMissing, writeAtomic, writeJsonImmutable } from '../../fs.js';
import { readJsonFile } from '../json-file.js';
import { writeModuleLog } from '../../module-log.js';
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

  private checked = { at: 0, value: 0 };

  /**
   * Changes whenever any process decides a report; chats compare it to rebuild
   * their prompt. Checked at most once a second, so chat turns rarely touch the disk.
   */
  revision(now = Date.now()): number {
    if (now - this.checked.at < 1_000) return this.checked.value;

    let value = 0;
    try {
      value = Math.floor(statSync(this.revisionPath).mtimeMs);
    } catch {
      // No decision has been made yet.
    }

    this.checked = { at: now, value };

    return value;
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

    const report = read.value as DreamingReport;

    return { ...report, ...(await this.latestReceipt(id, report)) };
  }

  /**
   * The newest decision. If it is unreadable, it is inferred from the one before:
   * after an apply only an undo was possible; after a proposal it is read as
   * dismissed, so an unreadable decision can never bring a consolidation back.
   */
  private async latestReceipt(id: string, report: DreamingReport): Promise<Receipt> {
    const files = await this.receiptFiles(id);
    let unreadable = 0;

    for (const file of [...files].reverse()) {
      const read = await readJsonFile(join(this.dir, id, file));
      if (read && !read.corrupt) return inferAfter(read.value as Receipt, unreadable);

      unreadable++;
    }

    return inferAfter({ status: report.status, decisions: report.decisions }, unreadable);
  }

  private async receiptFiles(id: string): Promise<string[]> {
    return (await readdir(join(this.dir, id)).catch(ifMissing([])))
      .filter((file) => /^\d{8}\.json$/.test(file))
      .sort();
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

    if (action === 'apply') await this.ensureCurrent(report, store);

    const decisions = [...report.decisions, { action, timestamp: new Date().toISOString() }];
    const status = action === 'apply' ? 'applied' : action === 'undo' ? 'undone' : 'dismissed';
    const published = await writeJsonImmutable(
      join(this.dir, id, `${String(decisions.length).padStart(8, '0')}.json`),
      { status, decisions },
    );

    if (!published) throw conflict('dreaming decision already changed; refresh the report');

    // Tells every process sharing this learning data, such as an agent embedded through the
    // library, that knowledge changed. Best-effort: the decision itself is already saved.
    await writeAtomic(this.revisionPath, `${Date.now()}\n`).catch((error: unknown) => {
      writeModuleLog('learning-agent', 'dreaming_revision_failed', { error: String(error) });
    });

    return { ...report, status, decisions };
  }

  /** A report can be applied only while every finding it changes is unchanged and fresh. */
  private async ensureCurrent(report: DreamingReport, store: LearningStore): Promise<void> {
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
}

type Receipt = Pick<DreamingReport, 'status' | 'decisions'>;

/** Apply the transitions for decisions that exist on disk but cannot be read. */
function inferAfter(receipt: Receipt, unreadable: number): Receipt {
  if (!unreadable) return receipt;

  const status =
    receipt.status === 'applied'
      ? 'undone'
      : receipt.status === 'proposed'
        ? 'dismissed'
        : receipt.status;

  return { status, decisions: receipt.decisions };
}
