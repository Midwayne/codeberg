import { createHash } from 'node:crypto';
import { readFile, readdir, stat, unlink, utimes } from 'node:fs/promises';
import { join } from 'node:path';
import { ifMissing, writeAtomic } from '../../core/fs.js';

/**
 * Very long strings inside a chat (screenshots, file dumps, big tool outputs)
 * are stored as separate text files under `.blobs/<chat id>/<sha256>.txt` and
 * replaced in the chat file by `{ "$codebergBlob": "<sha256>" }`. The chat file
 * stays small enough to parse, no single string has to hold the whole chat, and
 * loading puts every value back exactly as it was saved.
 */
export const SPILL_CHARS = 256 * 1024;

const KEY = '$codebergBlob';
/** Another process may have written a blob for a chat file it has not published yet. */
const PRUNE_GRACE_MS = 10 * 60 * 1000;

type BlobRef = { [KEY]: string };

export function blobDir(dir: string, id: string): string {
  return join(dir, '.blobs', id);
}

/** A copy of `value` with long strings replaced by blob references; the input is not changed. */
export async function spill<T>(dir: string, id: string, value: T): Promise<{ value: T; refs: Set<string> }> {
  const found = new Map<string, string>();
  const replaced = mapValues(value, (item) => {
    if (typeof item !== 'string' || item.length < SPILL_CHARS) return item;

    const hash = createHash('sha256').update(item).digest('hex');
    found.set(hash, item);

    return { [KEY]: hash } satisfies BlobRef;
  });

  for (const [hash, text] of found) {
    const path = join(blobDir(dir, id), `${hash}.txt`);
    // Content-addressed: an existing blob already holds exactly this text. Touching it
    // keeps a concurrent prune in another process from deleting it as unreferenced.
    const now = new Date();
    if (await utimes(path, now, now).then(() => true, ifMissing(false))) continue;

    await writeAtomic(path, text);
  }

  return { value: replaced, refs: new Set(found.keys()) };
}

export function hasBlobs(raw: string): boolean {
  return raw.includes(`"${KEY}"`);
}

/** Puts spilled strings back. A missing blob becomes a short notice so the rest of the chat still opens. */
export async function restore<T>(dir: string, id: string, value: T): Promise<T> {
  const hashes = new Set<string>();
  mapValues(value, (item) => {
    if (isRef(item)) hashes.add(item[KEY]);

    return item;
  });

  const texts = new Map<string, string>();
  for (const hash of hashes) {
    texts.set(hash, await readFile(join(blobDir(dir, id), `${hash}.txt`), 'utf8')
      .catch(() => '[This content could not be found on disk.]'));
  }

  return mapValues(value, (item) => isRef(item) ? texts.get(item[KEY]) ?? item : item);
}

/** Deletes blobs the chat no longer references, leaving recent ones for concurrent writers. */
export async function prune(dir: string, id: string, keep: Set<string>): Promise<void> {
  const folder = blobDir(dir, id);
  const files = await readdir(folder).catch(() => [] as string[]);
  const now = Date.now();

  await Promise.all(files.map(async (file) => {
    if (keep.has(file.replace(/\.txt$/, ''))) return;

    const path = join(folder, file);
    const info = await stat(path).catch(() => undefined);
    if (info && now - info.mtimeMs > PRUNE_GRACE_MS) await unlink(path).catch(() => undefined);
  }));
}

function isRef(value: unknown): value is BlobRef {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;

  const keys = Object.keys(value);

  return keys.length === 1 && keys[0] === KEY && /^[a-f0-9]{64}$/.test(String((value as BlobRef)[KEY]));
}

/** Maps every value depth-first, reusing unchanged objects and arrays. */
function mapValues<T>(value: T, visit: (item: unknown) => unknown): T {
  const walk = (item: unknown): unknown => {
    const mapped = visit(item);
    if (mapped !== item || !item || typeof item !== 'object') return mapped;

    if (Array.isArray(item)) {
      let changed = false;
      const next = item.map((entry) => {
        const result = walk(entry);
        if (result !== entry) changed = true;

        return result;
      });

      return changed ? next : item;
    }

    let next: Record<string, unknown> | undefined;
    for (const [key, entry] of Object.entries(item)) {
      const result = walk(entry);
      if (result !== entry) (next ??= { ...(item as Record<string, unknown>) })[key] = result;
    }

    return next ?? item;
  };

  return walk(value) as T;
}
