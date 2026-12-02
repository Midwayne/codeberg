import { readdir, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';

import { isMissing, writeAtomic, writeJsonAtomic } from '../../fs.js';
import { writeModuleLog } from '../../module-log.js';
import type { PortableEntry } from './types.js';

const SAFE_ID = /^[\w-]{1,120}$/;

/**
 * Per folder, shared by every store object in this process. Only the running
 * app writes the pack, so ordering within this process is enough.
 */
const folders = new Map<string, { chain: Promise<unknown>; started: number; written: number }>();

function folder(directory: string) {
  let state = folders.get(directory);
  if (!state) {
    state = { chain: Promise.resolve(), started: 0, written: 0 };
    folders.set(directory, state);
  }

  return state;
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
  removePack(): Promise<void> {
    const state = folder(this.directory);

    return this.locked(async () => {
      // Builds that started before the withdrawal must not publish after it.
      state.written = state.started;

      await rm(this.markdownPath, { force: true });
      await rm(this.jsonPath, { force: true });
    });
  }

  /** Short file changes for this folder run one at a time, in order. */
  locked<T>(run: () => Promise<T>): Promise<T> {
    const state = folder(this.directory);
    const next = state.chain.then(run);
    state.chain = next.catch(() => undefined);

    return next;
  }

  /** Mark the start of a build; its number decides whether it may still publish. */
  startBuild(): number {
    return ++folder(this.directory).started;
  }

  /**
   * Publish a build unless a newer build or a withdrawal came after it started,
   * or `allowed` no longer holds. Returns whether the files were written.
   */
  publish(build: number, markdown: string, json: string, allowed: () => boolean): Promise<boolean> {
    const state = folder(this.directory);

    return this.locked(async () => {
      if (build <= state.written || !allowed()) return false;

      await writeAtomic(this.jsonPath, json);
      await writeAtomic(this.markdownPath, markdown);
      state.written = build;

      return true;
    });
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
