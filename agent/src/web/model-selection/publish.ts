import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

import { ifMissing, writeJsonImmutable } from '../../core/fs.js';
import { parseModelsFile } from '../../core/models-file.js';
import type { ModelSettingsStore } from './settings.js';

/** Run only after listenWeb has verified the owner-only socket directory.
 * A fresh launcher directory scopes this immutable file to one invocation.
 */
export async function publishCatalog(socket: string, settings: ModelSettingsStore) {
  const bytes = await readFile(settings.catalogPath).catch(ifMissing(undefined));
  const file = bytes ? parseModelsFile(bytes.toString('utf8')) : { missing: true } as const;
  const defaults = await settings.defaults(file);
  const source = bytes ? createHash('sha256').update(bytes).digest('hex') : null;

  const path = join(dirname(socket), 'models-v1.json');
  await writeJsonImmutable(path, { source, defaults });
}
