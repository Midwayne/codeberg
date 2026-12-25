import { isDeepStrictEqual } from 'node:util';
import { cp, mkdir, readFile, readdir, realpath } from 'node:fs/promises';
import { join, resolve, sep } from 'node:path';
import { hash } from '../../core/message-fingerprint.js';
import { blobDir } from './blobs.js';
import { WebSessionStore, isValidSessionId } from './store.js';

async function checkBlobs(dir: string, id: string) {
  const raw = await readFile(join(dir, id + '.json'), 'utf8');
  const hashes = new Set<string>();
  JSON.parse(raw, (_, item) => {
    if (item && typeof item === 'object' && typeof item.$codebergBlob === 'string'
      && /^[a-f0-9]{64}$/.test(item.$codebergBlob)) hashes.add(item.$codebergBlob);

    return item;
  });

  for (const digest of hashes) {
    const bytes = await readFile(join(blobDir(dir, id), digest + '.txt'));
    if (hash(bytes) !== digest) throw new Error('Corrupt blob in chat ' + id);
  }
}

/** Offline conversion. Keep the authoritative directory intact until verification succeeds. */
export async function copySessions(source: string, destination: string, sqlite: boolean) {
  const root = await realpath(source);
  const files = await readdir(root);
  if (files.includes('sessions.sqlite') === sqlite) throw new Error('Unexpected source format');
  if (resolve(destination).startsWith(root + sep)) throw new Error('Destination must be outside source');
  await mkdir(destination, { mode: 0o700 });

  const from = new WebSessionStore(root, !sqlite);
  const to = new WebSessionStore(destination, sqlite);
  const ids = sqlite ? files.filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5))
    : (await from.list()).map((row) => row.id);

  for (const id of ids) {
    if (!isValidSessionId(id)) throw new Error('Invalid chat id ' + id);
    if (sqlite) await checkBlobs(root, id);
    const record = await from.load(id);
    if (!record || record.id !== id) throw new Error('Unreadable chat ' + id);
    await to.save(record);
    if (!isDeepStrictEqual(await to.load(id), record)) throw new Error('Verification failed for chat ' + id);
  }

  for (const file of files) {
    if (file.endsWith('.json') || file.startsWith('sessions.sqlite') || ['.meta', '.blobs'].includes(file)) continue;
    await cp(join(root, file), join(destination, file), { recursive: true, verbatimSymlinks: true });
  }

  if ((await to.list()).length !== ids.length) throw new Error('Chat count mismatch');

  return ids.length;
}
