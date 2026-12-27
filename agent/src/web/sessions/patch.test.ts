import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { blobDir, SPILL_CHARS } from './blobs.js';
import { chatPath } from './meta.js';
import { routeSessions } from './routes.js';
import { WebSessionStore } from './store.js';

vi.mock('node:fs/promises', { spy: true });

it('patches chat metadata without opening spilled messages or replacing missing references', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'chat-patch-'));
  const store = new WebSessionStore(dir, false);
  const server = createServer((req, res) => void routeSessions(req, res, store, req.url ?? ''));
  const path = chatPath(dir, 'chat');
  const folder = blobDir(dir, 'chat');
  const stored = async () => JSON.parse(await readFile(path, 'utf8')).messages;

  try {
    const record = await store.upsert({
      id: 'chat', responded: true,
      messages: [{ id: 'q', role: 'user', parts: [{ type: 'text', text: 'x'.repeat(SPILL_CHARS) }] }],
    });
    await store.setMessagePin('chat', 'q', true);
    const refs = await stored();

    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    const address = server.address();
    if (!address || typeof address === 'string') throw Error('Missing server address');

    const patch = (body: object) => fetch(`http://127.0.0.1:${address.port}/api/sessions/chat`, {
      method: 'PATCH', body: JSON.stringify(body),
    });

    vi.mocked(readFile).mockClear();
    expect((await patch({ title: 'Edited', pinned: true, read: true })).status).toBe(200);
    expect(vi.mocked(readFile).mock.calls.filter(([file]) => String(file).startsWith(folder))).toHaveLength(0);
    expect(await store.meta('chat')).toMatchObject({
      title: 'Edited', titleEdited: true, updatedAt: record.updatedAt, pinned: true, pinnedMessageIds: ['q'], turns: 1,
    });
    expect((await new WebSessionStore(dir, false).list())[0]?.unread).toBeUndefined();
    expect((await store.load('chat'))?.messages).toEqual(record.messages);

    await rm(folder, { recursive: true });
    expect((await patch({ archived: true })).status).toBe(200);
    expect(await stored()).toEqual(refs);
  } finally {
    server.close();
    await rm(dir, { recursive: true, force: true });
  }
});

it('pins and unpins a message without reading or replacing its stored attachment', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'message-pin-'));
  const store = new WebSessionStore(dir, false);
  const folder = blobDir(dir, 'chat');

  try {
    const url = 'data:image/png;base64,' + 'x'.repeat(SPILL_CHARS);
    const record = await store.upsert({
      id: 'chat',
      messages: [{ id: 'q', role: 'user', parts: [{ type: 'file', mediaType: 'image/png', url }] }],
    });
    const path = chatPath(dir, 'chat');
    const stored = JSON.parse(await readFile(path, 'utf8')).messages;

    vi.mocked(readFile).mockClear();
    expect(await store.setMessagePin('chat', 'q', true)).toEqual(['q']);
    expect(vi.mocked(readFile).mock.calls.some(([file]) => String(file).startsWith(folder))).toBe(false);
    expect((await new WebSessionStore(dir, false).load('chat'))?.messages).toEqual(record.messages);

    await rm(folder, { recursive: true });
    expect(await store.setMessagePin('chat', 'q', false)).toEqual([]);
    expect(JSON.parse(await readFile(path, 'utf8')).messages).toEqual(stored);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

it.skipIf(!process.env.CODEBERG_AGENT_WORKER)('applies a combined SQLite patch without losing the transcript', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'native-chat-patch-'));
  const store = new WebSessionStore(dir, true);

  try {
    const record = await store.upsert({
      id: 'chat',
      model: { key: 'sample', effort: 'provider-default' },
      messages: [{ id: 'q', role: 'user', parts: [{ type: 'text', text: 'question' }] }],
    });

    expect(await store.patch('chat', { title: 'New', flags: { archived: true }, model: null })).toBe(true);

    const saved = await store.load('chat');
    expect(saved).toMatchObject({
      title: 'New', archived: true, messages: record.messages, updatedAt: record.updatedAt,
    });
    expect(saved).not.toHaveProperty('model');
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
