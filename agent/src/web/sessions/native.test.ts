import { mkdtemp, rm, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';
import { WebSessionStore } from './store.js';

it.skipIf(!process.env.CODEBERG_AGENT_WORKER)('indexes deltas and drops edited text and deleted chats', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'native-session-'));
  vi.stubEnv('CODEBERG_SESSION_BACKEND', 'sqlite');
  try {
    const store = new WebSessionStore(dir);
    const messages = ['a needle!', 'two'].map((text, i) => ({
      id: String(i), role: 'user' as const, parts: [{ type: 'text' as const, text }],
    }));
    await store.upsert({ id: 'a', messages });
    expect(await stat(join(dir, 'sessions.sqlite'))).toBeTruthy();
    await store.setMessagePin('a', '0', true);
    expect(await store.search('EED', 'pinned-messages')).toHaveLength(1);

    await store.upsert({ id: 'a', messages: messages.slice(1) });
    expect(await store.search('needle')).toEqual([]);
    expect((await store.load('a'))?.messages).toEqual(messages.slice(1));
    expect(await store.search('wo')).toHaveLength(1);
    await store.remove('a');
    expect(await store.list()).toEqual([]);
  } finally {
    vi.unstubAllEnvs();
    await rm(dir, { recursive: true, force: true });
  }
});

it.skipIf(!process.env.CODEBERG_AGENT_WORKER)('round trips legacy blobs and exports changes made after cutover', async () => {
  const { copySessions } = await import('./copy.js');
  const root = await mkdtemp(join(tmpdir(), 'copy-session-'));
  try {
    const source = new WebSessionStore(join(root, 'legacy'), false);
    const parts = [{ type: 'text' as const, text: 'x'.repeat(270000) }];
    await source.upsert({ id: 'a', messages: [{ id: 'm', role: 'user', parts }] });
    const db = join(root, 'native');
    await copySessions(source.dir, db, true);
    const sqlite = new WebSessionStore(db, true);
    expect(await sqlite.load('a')).toEqual(await source.load('a'));
    await sqlite.rename('a', 'new title');
    const backup = join(root, 'backup');
    await copySessions(db, backup, false);
    expect(await new WebSessionStore(backup, false).load('a')).toEqual(await sqlite.load('a'));
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
