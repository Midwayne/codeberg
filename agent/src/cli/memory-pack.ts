import { readFile } from 'node:fs/promises';

import { isMissing } from '../core/fs.js';
import { ensurePortableActive, readPortableFormat } from '../core/learning/portable/load.js';
import { PortableStore } from '../core/learning/portable/store.js';
import type { PortableMemoryPack } from '../core/learning/portable/types.js';
import { LearningSettingsStore } from '../core/learning/settings.js';
import type { LearningStore } from '../core/learning/store.js';

/**
 * Print where the memory pack is. Only the running Codeberg app writes it, so
 * this command reads and reports, and never changes a file.
 */
export async function memoryPackPath(store: LearningStore, args: string[]): Promise<string> {
  const format = readPortableFormat(formatArgument(args));
  ensurePortableActive(await new LearningSettingsStore(store.root).current());

  const files = new PortableStore(store.root);
  const pack = await readPack(files.jsonPath);

  if (!pack)
    throw new Error(
      'No memory pack yet. Start Codeberg with sharing on; it writes the pack and keeps it current.',
    );

  if (pack.pending)
    console.error(`${pack.pending} finding(s) are waiting to be ported while Codeberg runs.`);

  if (pack.skipped)
    console.error(
      `${pack.skipped} finding(s) could not be ported; they are retried when they change.`,
    );

  return format === 'json' ? files.jsonPath : files.markdownPath;
}

async function readPack(path: string): Promise<PortableMemoryPack | undefined> {
  try {
    return JSON.parse(await readFile(path, 'utf8')) as PortableMemoryPack;
  } catch (error) {
    if (isMissing(error)) return undefined;

    throw new Error(`The memory pack at ${path} could not be read: ${String(error)}`);
  }
}

/** Accepts `--format json` and `--format=json`; anything else is an error, never ignored. */
export function formatArgument(args: string[]): string | undefined {
  if (!args.length) return undefined;

  const joined = /^--format=(.+)$/.exec(args[0])?.[1];
  if (joined && args.length === 1) return joined;

  if (args[0] === '--format' && args[1] && args.length === 2) return args[1];

  throw new Error('Usage: memory-pack [--format markdown|json]');
}
