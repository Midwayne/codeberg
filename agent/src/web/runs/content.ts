import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

import { hash } from '../../core/message-fingerprint.js';

/** Validate the reference before resolving a path and the bytes before parsing JSON. */
export async function readJournalContent(directory: string, reference: unknown, kind: 'message' | 'payload') {
  if (typeof reference !== 'string' || !/^[0-9a-f]{64}$/.test(reference)) {
    throw new Error('Invalid journal reference');
  }

  const name = kind === 'message' ? `${reference}.json` : reference;
  const bytes = await readFile(join(directory, name));

  if (hash(bytes) !== reference) {
    throw new Error(`Damaged journal ${kind}`);
  }

  return bytes.toString('utf8');
}
