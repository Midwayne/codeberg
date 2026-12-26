import { mkdtemp, readFile, rm, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';
import { LocalWorker } from '../../core/local-worker.js';
import { NativeSessions } from './native.js';
import { RunJournal } from '../runs/journal.js';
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
    const journal = new RunJournal(join(db, '.runs', 'a', 'r'));
    await journal.create({ id: 'r', chatId: 'a', requestId: 'r', fingerprint: 'a', createdAt: 1, status: 'completed' });
    const event = { kind: 'tool' as const, state: 'completed' as const, id: 'c', name: 'test', output: 'y'.repeat(70000) };
    await journal.append(event);
    await journal.close();

    const backup = join(root, 'backup');
    await copySessions(db, backup, false);
    const raw = await readFile(join(backup, '.runs', 'a', 'r', 'events.jsonl'), 'utf8');
    expect(JSON.parse(raw)).toEqual(event);
    expect(await new WebSessionStore(backup, false).load('a')).toEqual(await sqlite.load('a'));
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

it.skipIf(!process.env.CODEBERG_AGENT_WORKER)('rejects a stale writer and preserves the committed revision', async () => {
  const { openSessions } = await import('./native.js');
  const dir = await mkdtemp(join(tmpdir(), 'session-conflict-'));
  try {
    const first = openSessions(dir, true)!;
    const second = new WebSessionStore(dir, true);
    const record = await second.upsert({ id: 'a', messages: [] });
    await expect(first.editing('a', async () => {
      await second.rename('a', 'later');
      await first.save({ ...record, title: 'stale' });
    })).rejects.toThrow('chat changed');
    expect((await second.meta('a'))?.title).toBe('later');
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

it.skipIf(!process.env.CODEBERG_AGENT_WORKER)('preserves literal Unicode matches, paging and server ownership', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'session-unicode-'));
  try {
    const store = new WebSessionStore(dir, true);
    const messages = ['İstanbul', '雪🍊"大', 'other'].map((text, i) => ({
      role: 'user' as const, id: String(i), parts: [{ type: 'text' as const, text }],
    }));
    await store.upsert({ id: 'a', messages, serverRunId: 'active' });
    await store.upsert({ id: 'a', messages: [] });
    expect((await store.page('a', 1, 1))?.messages).toEqual([messages[1]]);
    expect(await store.search('雪🍊"大')).toMatchObject([{ messageId: '1' }]);
    expect(await store.search('STAN')).toMatchObject([{ messageId: '0' }]);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

it.skipIf(!process.env.CODEBERG_AGENT_WORKER)('transfers SQLite hashes only for edits and reads fresh metadata', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'session-meta-'));
  const worker = new LocalWorker(dir, process.env.CODEBERG_AGENT_WORKER!);
  const native = new NativeSessions(worker);
  const store = new WebSessionStore(dir, true);
  const request = vi.spyOn(worker, 'request');

  try {
    expect(await native.meta('a')).toBeNull();
    await store.upsert({ id: 'a', messages: [{ id: 'one', role: 'user', parts: [] }] });

    expect((await native.meta('a'))?.turns).toBe(1);
    expect(await request.mock.results.at(-1)?.value).toEqual({
      revision: expect.any(String),
      meta: expect.objectContaining({ id: 'a' }),
    });

    await store.rename('a', 'updated');
    expect((await native.meta('a'))?.title).toBe('updated');

    await native.editing('a', async () => {
      expect(await request.mock.results.at(-1)?.value).toMatchObject({ hashes: [expect.any(String)] });
    });
  } finally {
    worker.cancel();
    await rm(dir, { recursive: true, force: true });
  }
});
