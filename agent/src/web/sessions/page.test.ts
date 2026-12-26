import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { blobDir, SPILL_CHARS } from './blobs.js';
import { WebSessionStore } from './store.js';

vi.mock('node:fs/promises', { spy: true });

it('restores only blobs on the requested JSON page and retains chat metadata', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'session-page-'));
  const store = new WebSessionStore(dir, false);
  const folder = blobDir(dir, 'chat');
  const messages = ['a', 'b', 'c'].map((id) => ({
    id,
    role: 'user' as const,
    parts: [{ type: 'text' as const, text: id.repeat(SPILL_CHARS) }],
  }));

  try {
    const record = await store.upsert({ id: 'chat', title: 'Title', messages });
    vi.mocked(readFile).mockClear();

    expect(await store.page('chat', 1, 1)).toEqual({ ...record, messages: [messages[1]] });
    expect(await store.page('chat', 3)).toEqual({ ...record, messages: [] });

    const reads = vi.mocked(readFile).mock.calls.filter(([path]) => String(path).startsWith(folder));
    expect(reads).toHaveLength(1);
    expect(await store.load('chat')).toEqual(record);

    await rm(folder, { recursive: true });
    const full = await store.load('chat');
    const page = await store.page('chat', 2, 1);

    expect(page).toEqual({ ...record, messages: full?.messages.slice(2) });
    expect(page?.messages[0]?.parts[0]).toMatchObject({ type: 'text', text: expect.any(String) });
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

it('applies the page bounds to inline messages too', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'session-inline-'));
  const store = new WebSessionStore(dir, false);
  const messages = Array.from({ length: 402 }, (_, i) => ({
    id: String(i), role: 'user' as const, parts: [],
  }));

  try {
    await store.upsert({ id: 'chat', messages });

    expect((await store.page('chat', 1, 500))?.messages).toEqual(messages.slice(1, 401));
    expect((await store.page('chat', -1, 0))?.messages).toEqual([messages[0]]);
    expect(await store.page('unknown', 0)).toBeNull();
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
