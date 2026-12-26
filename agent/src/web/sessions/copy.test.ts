import { mkdir, mkdtemp, readdir, rm, symlink } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it } from 'vitest';

import { copySessions } from './copy.js';

it('rejects a destination reached through a link back into the source before writing anything', async () => {
  const root = await mkdtemp(join(tmpdir(), 'session-copy-'));

  try {
    const source = join(root, 'source');
    const alias = join(root, 'alias');
    await mkdir(source);
    await symlink(source, alias, 'junction');

    await expect(copySessions(source, join(alias, 'backup'), false)).rejects.toThrow('outside source');
    expect(await readdir(source)).toEqual([]);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
