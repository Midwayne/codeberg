import { readdir, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';

import { isMissing, writeAtomic, writeJsonAtomic } from '../../fs.js';
import type { PortableEntry } from './types.js';

const SAFE_ID = /^[\w-]{1,120}$/;

/** Pack writes and withdrawals for one folder run in order, across store instances. */
const packQueues = new Map<string, Promise<unknown>>();

function exclusive<T>(directory: string, run: () => Promise<T>): Promise<T> {
  const next = (packQueues.get(directory) ?? Promise.resolve()).then(run);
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
    try {
      return JSON.parse(await readFile(this.skippedPath, 'utf8')) as Record<string, string>;
    } catch (error) {
      if (isMissing(error)) return {};

      throw error;
    }
  }

  async setSkipped(skipped: Record<string, string>): Promise<void> {
    await writeJsonAtomic(this.skippedPath, skipped);
  }

  private get skippedPath(): string {
    return join(this.directory, 'skipped.json');
  }

  /** Withdraw the files other agents read; saved entries stay for when sharing returns. */
  removePack(): Promise<void> {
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
    try {
      return JSON.parse(
        await readFile(join(this.directory, 'entries', file), 'utf8'),
      ) as PortableEntry;
    } catch (error) {
      // An entry removed between listing and reading is simply gone.
      if (isMissing(error)) return undefined;

      throw error;
    }
  }
}
