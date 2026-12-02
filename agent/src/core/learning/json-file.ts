import { readFile, rename } from 'node:fs/promises';

import { isMissing } from '../fs.js';
import { writeModuleLog } from '../module-log.js';

export type JsonRead = { value: unknown; corrupt: false } | { value: undefined; corrupt: true };

/**
 * Read a JSON file that chats depend on. Missing reads as undefined; an
 * unreadable file is logged and reported as corrupt instead of throwing, so one
 * bad file never stops chats or learning.
 */
export async function readJsonFile(path: string): Promise<JsonRead | undefined> {
  let raw: string;
  try {
    raw = await readFile(path, 'utf8');
  } catch (error) {
    if (isMissing(error)) return undefined;

    throw error;
  }

  try {
    return { value: JSON.parse(raw) as unknown, corrupt: false };
  } catch (error) {
    writeModuleLog('learning-agent', 'corrupt_file', { path, error: String(error) });

    return { value: undefined, corrupt: true };
  }
}

/** Keep a corrupt file for inspection before it is replaced. */
export async function setAsideCorrupt(path: string): Promise<void> {
  try {
    await rename(path, `${path}.corrupt-${Date.now()}`);
  } catch (error) {
    if (!isMissing(error)) throw error;
  }
}
