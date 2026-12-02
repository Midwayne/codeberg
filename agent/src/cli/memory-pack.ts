import { join } from 'node:path';

import { writeAtomic } from '../core/fs.js';
import {
  formatPortableMemory,
  loadPortableMemory,
  readPortableFormat,
} from '../core/learning/portable/load.js';
import { ProfileStore } from '../core/learning/profile/store.js';
import { LearningSettingsStore } from '../core/learning/settings.js';
import type { LearningStore } from '../core/learning/store.js';

/** Write the project's portable memory pack and return its path. */
export async function writeMemoryPack(store: LearningStore, args: string[]): Promise<string> {
  const index = args.indexOf('--format');
  const format = readPortableFormat(index >= 0 ? (args[index + 1] ?? '') : undefined);

  const pack = await loadPortableMemory({
    store,
    profile: new ProfileStore(store.root),
    settings: await new LearningSettingsStore(store.root).current(),
  });

  const stamp = pack.generated_at.replaceAll(':', '-');
  const path = join(store.root, 'portable', `${stamp}.${format === 'json' ? 'json' : 'md'}`);
  await writeAtomic(path, formatPortableMemory(pack, format));

  return path;
}
