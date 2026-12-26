import { mkdtemp, readFile, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { blobDir, SPILL_CHARS } from './blobs.js';
import { WebSessionStore } from './store.js';

vi.mock('node:fs/promises', { spy: true });

it('reads only conversational blobs for chat search, pinned results and filtered lists', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'search-blobs-'));
  const store = new WebSessionStore(dir, false);
  const big = 'x'.repeat(SPILL_CHARS);

  try {
    await store.upsert({
      id: 'chat',
      messages: [{
        id: 'm',
        role: 'assistant',
        parts: [
          { type: 'reasoning', text: big + 'private' },
          { type: 'text', text: big + 'needle' },
        ],
      }],
    });
    await store.setMessagePin('chat', 'm', true);

    const folder = blobDir(dir, 'chat');
    expect(await readdir(folder)).toHaveLength(2);
    vi.mocked(readFile).mockClear();

    expect(await store.search('needle')).toMatchObject([{ messageId: 'm' }]);
    expect(await store.search('needle', 'pinned-messages')).toMatchObject([{ messageId: 'm' }]);
    expect(await store.list('needle')).toMatchObject([{ id: 'chat' }]);

    const reads = vi.mocked(readFile).mock.calls.filter(([path]) => String(path).startsWith(folder));
    expect(reads).toHaveLength(3);

    await rm(folder, { recursive: true });
    expect(await store.search('needle')).toEqual([]);
    expect(await store.search('could not be found')).toMatchObject([{ messageId: 'm' }]);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
