import { join } from 'node:path';

import { writeJsonAtomic } from '../../fs.js';
import { readJsonFile, setAsideCorrupt } from '../json-file.js';
import type { ProfileNote } from './types.js';

/**
 * Writers share one queue and revision per file, so the chat `remember` tool,
 * the background extractor and the settings page never race each other.
 */
const files = new Map<
  string,
  { queue: Promise<unknown>; revision: number; listeners: Set<() => void> }
>();

function shared(path: string) {
  let entry = files.get(path);
  if (!entry) {
    entry = { queue: Promise.resolve(), revision: 0, listeners: new Set() };
    files.set(path, entry);
  }

  return entry;
}

/** One small JSON file per project. */
export class ProfileStore {
  readonly path: string;

  constructor(root: string) {
    this.path = join(root, 'profile', 'notes.json');
  }

  /** Increments on every write in this process; chats rebuild their prompt when it changes. */
  get revision(): number {
    return shared(this.path).revision;
  }

  /** A corrupt file reads as no notes, so chats keep working. */
  async list(): Promise<ProfileNote[]> {
    const read = await readJsonFile(this.path);
    const notes = (read?.value as { notes?: unknown } | undefined)?.notes;

    return Array.isArray(notes) ? (notes as ProfileNote[]) : [];
  }

  /** Called after any writer changes this file, including chat tools with their own store. */
  onChange(listener: () => void): () => void {
    const { listeners } = shared(this.path);
    listeners.add(listener);

    return () => listeners.delete(listener);
  }

  /** Read, transform and write under the shared lock. */
  update(change: (notes: ProfileNote[]) => ProfileNote[]): Promise<ProfileNote[]> {
    const entry = shared(this.path);
    const next = entry.queue.then(async () => {
      // A corrupt file is kept aside rather than silently overwritten.
      if ((await readJsonFile(this.path))?.corrupt) await setAsideCorrupt(this.path);

      const current = await this.list();
      const notes = change(current);

      // An unchanged profile is not rewritten, so chats keep their cached prompt.
      if (JSON.stringify(notes) === JSON.stringify(current)) return notes;

      await writeJsonAtomic(this.path, { schema_version: 1, notes });
      entry.revision++;

      for (const listener of entry.listeners) listener();

      return notes;
    });

    entry.queue = next.catch(() => undefined);

    return next;
  }

  async remove(id: string): Promise<boolean> {
    let removed = false;

    await this.update((notes) => {
      removed = notes.some((note) => note.id === id);

      return notes.filter((note) => note.id !== id);
    });

    return removed;
  }
}
