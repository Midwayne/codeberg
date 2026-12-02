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
  const index = args.indexOf('--format');
  const format = readPortableFormat(index >= 0 ? (args[index + 1] ?? '') : undefined);

  const settings = await new LearningSettingsStore(store.root).current();
  ensurePortableActive(settings);

  const portable = new PortableMemory(store, new ProfileStore(store.root), () => settings);
  const pack = await portable.build();

  if (pack.pending)
    console.error(`${pack.pending} finding(s) are waiting to be ported while Codeberg runs.`);

  if (pack.skipped)
    console.error(
      `${pack.skipped} finding(s) could not be ported; they are retried when they change.`,
    );

  return format === 'json' ? portable.files.jsonPath : portable.files.markdownPath;
}
