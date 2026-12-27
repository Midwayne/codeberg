import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { blobDir, SPILL_CHARS } from './blobs.js';
import { chatPath, metaPath } from './meta.js';
import { WebSessionStore } from './store.js';

vi.mock('node:fs/promises', { spy: true });

it('rebuilds missing and stale chat summaries without reading spilled content', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'session-meta-'));
  const store = new WebSessionStore(dir, false);
  const folder = blobDir(dir, 'chat');
  const path = chatPath(dir, 'chat');
  const sidecar = metaPath(dir, 'chat');

  try {
    const record = await store.upsert({
      id: 'chat',
      title: 'First',
      responded: true,
      messages: [
        { id: 'q', role: 'user', parts: [{ type: 'text', text: 'x'.repeat(SPILL_CHARS) }] },
        { id: 'a', role: 'assistant', parts: [{ type: 'text', text: 'y'.repeat(SPILL_CHARS) }] },
      ],
    });

    await rm(sidecar);
    vi.mocked(readFile).mockClear();

    const fresh = new WebSessionStore(dir, false);
    expect(await fresh.list()).toMatchObject([{ title: 'First', turns: 1, unread: true }]);

    const saved = JSON.parse(await readFile(path, 'utf8'));
    await writeFile(path, JSON.stringify({ ...saved, title: 'Changed', pinned: true }));

    expect(await fresh.list()).toMatchObject([{ title: 'Changed', turns: 1, pinned: true }]);
    expect(JSON.parse(await readFile(sidecar, 'utf8')).meta).toMatchObject({ title: 'Changed', turns: 1 });
    expect(vi.mocked(readFile).mock.calls.filter(([file]) => String(file).startsWith(folder))).toHaveLength(0);

    expect((await fresh.load('chat'))?.messages).toEqual(record.messages);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
