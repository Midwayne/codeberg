import { access, mkdir, readdir, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';

import { isMissing, writeAtomic, writeJsonAtomic } from '../../fs.js';
import { withFileLock } from '../../fs-lock.js';
import { writeModuleLog } from '../../module-log.js';
import type { PortableEntry } from './types.js';

const SAFE_ID = /^[\w-]{1,120}$/;

/** Pack writes and withdrawals for one folder run in order, across store instances. */
const packQueues = new Map<string, Promise<unknown>>();

/** Builds and withdrawals queued or running in this process, per folder. */
const inFlight = new Map<string, number>();

const PACK_LOCK = {
  timeoutMs: 30_000,
  intervalMs: 50,
  staleMs: 2 * 60_000,
  busy: () => new Error('the memory pack is being written by another Codeberg process'),
};

/** In order within this process, and under a lock file shared with the CLI. */
function exclusive<T>(directory: string, run: () => Promise<T>): Promise<T> {
  const acrossProcesses = async () => {
    await mkdir(directory, { recursive: true });

    return withFileLock(join(directory, '.pack-lock'), PACK_LOCK, run);
  };
  inFlight.set(directory, (inFlight.get(directory) ?? 0) + 1);

  const next = (packQueues.get(directory) ?? Promise.resolve())
    .then(acrossProcesses)
    .finally(() => inFlight.set(directory, inFlight.get(directory)! - 1));

  packQueues.set(
    directory,
    next.catch(() => undefined),
  );

  return next;
}

/**
 * One file per rewritten finding, plus the assembled pack at fixed paths that
 * other agents can read directly.
 */
export class PortableStore {
  readonly directory: string;

  constructor(root: string) {
    this.directory = join(root, 'portable');
  }

  get markdownPath(): string {
    return join(this.directory, 'memory.md');
  }

  get jsonPath(): string {
    return join(this.directory, 'memory.json');
  }

  async list(): Promise<PortableEntry[]> {
    let files: string[];
    try {
      files = await readdir(join(this.directory, 'entries'));
    } catch (error) {
      if (isMissing(error)) return [];

      throw error;
    }

    const entries = await Promise.all(
      files.filter((file) => file.endsWith('.json')).map((file) => this.read(file)),
    );

    return entries.filter((entry): entry is PortableEntry => Boolean(entry));
  }

  async put(entry: PortableEntry): Promise<void> {
    await writeJsonAtomic(this.entryPath(entry.source.artifact_id), entry);
  }

  async remove(artifactId: string): Promise<void> {
    await rm(this.entryPath(artifactId), { force: true });
  }

  /** Findings whose rewrite was rejected, by fingerprint; retried only once they change. */
  async skipped(): Promise<Record<string, string>> {
    const value = await this.readJson(this.skippedPath);

    // A corrupt file only loses skip marks; those findings are tried again.
    return value && typeof value === 'object' && !Array.isArray(value)
      ? (value as Record<string, string>)
      : {};
  }

  async setSkipped(skipped: Record<string, string>): Promise<void> {
    await writeJsonAtomic(this.skippedPath, skipped);
  }

  private get skippedPath(): string {
    return join(this.directory, 'skipped.json');
  }

  /** Withdraw the files other agents read; saved entries stay for when sharing returns. */
  async removePack(): Promise<void> {
    // Nothing published and nothing being written here: no lock needed. Other
    // processes re-check settings inside the lock before writing.
    if (!inFlight.get(this.directory) && !(await this.packExists()) && !(await this.lockHeld()))
      return;

    return this.locked(async () => {
      await rm(this.markdownPath, { force: true });
      await rm(this.jsonPath, { force: true });
    });
  }

  /**
   * Builds and withdrawals for this folder run one at a time, in order. A build
   * that reads its inputs inside the lock can never be overwritten by an older one.
   */
  locked<T>(run: () => Promise<T>): Promise<T> {
    return exclusive(this.directory, run);
  }

  /** Another process, such as the CLI, may be about to write the pack. */
  private async lockHeld(): Promise<boolean> {
    return access(join(this.directory, '.pack-lock')).then(
      () => true,
      () => false,
    );
  }

  private async packExists(): Promise<boolean> {
    const found = await Promise.all(
      [this.markdownPath, this.jsonPath].map((path) =>
        access(path).then(
          () => true,
          () => false,
        ),
      ),
    );

    return found.some(Boolean);
  }

  /** Call only inside {@link locked}. */
  async writePack(markdown: string, json: string): Promise<void> {
    await writeAtomic(this.jsonPath, json);
    await writeAtomic(this.markdownPath, markdown);
  }

  private entryPath(artifactId: string): string {
    if (!SAFE_ID.test(artifactId)) throw new Error(`invalid knowledge id: ${artifactId}`);

    return join(this.directory, 'entries', `${artifactId}.json`);
  }

  private async read(file: string): Promise<PortableEntry | undefined> {
    const entry = (await this.readJson(join(this.directory, 'entries', file))) as
      | PortableEntry
      | undefined;

    // A corrupt entry, or one with an unusable id, is left out so it never breaks the pack.
    const id = entry?.source?.artifact_id;

    return typeof id === 'string' && SAFE_ID.test(id) ? entry : undefined;
  }

  /** Missing or unreadable JSON reads as undefined; corrupt files are logged, never fatal. */
  private async readJson(path: string): Promise<unknown> {
    let raw: string;
    try {
      raw = await readFile(path, 'utf8');
    } catch (error) {
      if (isMissing(error)) return undefined;

      throw error;
    }

    try {
      return JSON.parse(raw) as unknown;
    } catch (error) {
      writeModuleLog('learning-agent', 'portable_file_corrupt', { path, error: String(error) });

      return undefined;
    }
  }
}
