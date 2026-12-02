import { ensurePortableActive, readPortableFormat } from '../core/learning/portable/load.js';
import { PortableMemory } from '../core/learning/portable/memory.js';
import { ProfileStore } from '../core/learning/profile/store.js';
import { LearningSettingsStore } from '../core/learning/settings.js';
import type { LearningStore } from '../core/learning/store.js';

/**
 * Rebuild the pack from saved rewrites and return its path. Rewrites happen
 * in the app's background learning; this command makes no model calls.
 */
export async function writeMemoryPack(store: LearningStore, args: string[]): Promise<string> {
  const format = readPortableFormat(formatArgument(args));

  // A fresh read each time: the app may change settings while this process waits for the lock.
  const savedSettings = () => new LearningSettingsStore(store.root).current();
  const settings = await savedSettings();
  ensurePortableActive(settings);

  const portable = new PortableMemory(
    store,
    new ProfileStore(store.root),
    () => settings,
    savedSettings,
  );
  const pack = await portable.build();

  // Sharing was turned off while waiting: nothing was written.
  ensurePortableActive(await savedSettings());

  if (pack.pending)
    console.error(`${pack.pending} finding(s) are waiting to be ported while Codeberg runs.`);

  if (pack.skipped)
    console.error(
      `${pack.skipped} finding(s) could not be ported; they are retried when they change.`,
    );

  return format === 'json' ? portable.files.jsonPath : portable.files.markdownPath;
}

/** Accepts `--format json` and `--format=json`; anything else is an error, never ignored. */
export function formatArgument(args: string[]): string | undefined {
  if (!args.length) return undefined;

  const joined = /^--format=(.+)$/.exec(args[0])?.[1];
  if (joined && args.length === 1) return joined;

  if (args[0] === '--format' && args[1] && args.length === 2) return args[1];

  throw new Error('Usage: memory-pack [--format markdown|json]');
}
