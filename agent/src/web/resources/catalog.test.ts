import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { ResourceSettings } from '../resources.js';
import * as storage from '../sessions/run-storage.js';
import { WebSessionStore } from '../sessions/store.js';

it('measures run storage only for chats eligible for cleanup and frees the previewed bytes', async () => {
  const home = await mkdtemp(join(tmpdir(), 'codeberg-preview-'));
  const sessions = new WebSessionStore(join(home, 'web-sessions'));
  const resources = new ResourceSettings({ home, sessions, env: {} });
  const sizes = vi.spyOn(storage, 'sessionRunBytes');

  try {
    for (const id of ['old', 'pinned', 'recent']) {
      const updatedAt = id === 'recent' ? Date.now() : 1;
      await sessions.save({ id, title: id, messages: [], createdAt: 1, updatedAt, pinned: id === 'pinned' });

      const run = join(sessions.dir, '.runs', id, 'run');
      await mkdir(run, { recursive: true });
      await writeFile(join(run, 'events.jsonl'), '{}\n'.repeat(1024));
    }

    await writeFile(join(sessions.dir, 'broken.json'), '{');
    await writeFile(join(sessions.dir, 'undated.json'), '{"id":"undated"}');

    const preview = await resources.preview(30);
    const chats = preview.categories.find((row) => row.category === 'chats')!;

    expect(chats.count).toBe(1);
    expect(chats.bytes).toBeGreaterThan(3072);
    expect(sizes.mock.calls).toEqual([[sessions.dir, 'old']]);

    const result = await resources.cleanup({ categories: ['chats'], olderThanDays: 30 });

    expect(result.deletedChatIds).toEqual(['old']);
    expect(result.bytesFreed).toBe(chats.bytes);
  } finally {
    sizes.mockRestore();
    await rm(home, { recursive: true, force: true });
  }
});
