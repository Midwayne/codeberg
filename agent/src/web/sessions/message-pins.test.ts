import type { UIMessage } from 'ai';
import { mkdtemp, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';

import { routeSessions } from './routes.js';
import { WebSessionStore } from './store.js';

const cleanup: (() => Promise<void> | void)[] = [];

afterEach(async () => {
  for (const step of cleanup.splice(0).reverse()) await step();
});

function message(id: string, role: 'user' | 'assistant', text: string): UIMessage {
  return { id, role, parts: [{ type: 'text', text }] };
}

const transcript = [message('u1', 'user', 'How does auth work?'), message('a1', 'assistant', 'Tokens.')];

async function tempStore(): Promise<WebSessionStore> {
  const root = await mkdtemp(join(tmpdir(), 'cberg-message-pins-'));
  cleanup.push(() => rm(root, { recursive: true, force: true }));

  return new WebSessionStore(join(root, 'sessions'));
}

async function serve(store: WebSessionStore): Promise<string> {
  const server = createServer((req, res) => void routeSessions(req, res, store, req.url ?? ''));
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  cleanup.push(() => new Promise<void>((resolve) => server.close(() => resolve())));

  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no port');

  return `http://127.0.0.1:${address.port}`;
}

function patchPin(base: string, chat: string, body: unknown): Promise<Response> {
  return fetch(`${base}/api/sessions/${chat}/pins`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
}

describe('message pins in the session store', () => {
  it('pins and unpins a message without reordering the sidebar', async () => {
    const store = await tempStore();
    const saved = await store.upsert({ id: 'chat', messages: transcript });

    expect(await store.setMessagePin('chat', 'a1', true)).toEqual(['a1']);
    expect(await store.setMessagePin('chat', 'u1', true)).toEqual(['a1', 'u1']);
    expect(await store.setMessagePin('chat', 'a1', false)).toEqual(['u1']);

    const meta = await store.meta('chat');
    expect(meta?.pinnedMessageIds).toEqual(['u1']);
    expect(meta?.updatedAt).toBe(saved.updatedAt);
  });

  it('accepts a pin for a reply not saved yet, keeping it when the reply lands and dropping it otherwise', async () => {
    const store = await tempStore();
    await store.upsert({ id: 'chat', messages: [transcript[0]] });

    // The reply finished in the browser, but its save has not reached the server yet.
    expect(await store.setMessagePin('chat', 'a1', true)).toEqual(['a1']);
    expect((await store.upsert({ id: 'chat', messages: transcript })).pinnedMessageIds).toEqual(['a1']);

    await store.setMessagePin('chat', 'never-saved', true);
    expect((await store.upsert({ id: 'chat', messages: transcript })).pinnedMessageIds).toEqual(['a1']);

    expect(await store.setMessagePin('missing', 'u1', true)).toBeNull();
  });

  it('keeps pins across message saves and drops pins whose message was edited away', async () => {
    const store = await tempStore();
    await store.upsert({ id: 'chat', messages: transcript });
    await store.setMessagePin('chat', 'u1', true);
    await store.setMessagePin('chat', 'a1', true);

    const longer = [...transcript, message('u2', 'user', 'And sessions?')];
    expect((await store.upsert({ id: 'chat', messages: longer })).pinnedMessageIds).toEqual(['u1', 'a1']);

    const regenerated = [transcript[0], message('a2', 'assistant', 'Cookies.')];
    expect((await store.upsert({ id: 'chat', messages: regenerated })).pinnedMessageIds).toEqual(['u1']);

    await store.setFlags('chat', { pinned: true });
    expect((await store.load('chat'))?.pinnedMessageIds).toEqual(['u1']);
  });
});

describe('GET and PATCH /api/sessions/:id/pins', () => {
  it('lists, pins, and unpins messages over HTTP', async () => {
    const store = await tempStore();
    await store.upsert({ id: 'chat', messages: transcript });
    const base = await serve(store);

    expect(await (await fetch(`${base}/api/sessions/chat/pins`)).json()).toEqual({ messageIds: [] });

    const pinned = await patchPin(base, 'chat', { messageId: 'a1', pinned: true });
    expect(await pinned.json()).toEqual({ messageIds: ['a1'] });
    expect(await (await fetch(`${base}/api/sessions/chat/pins`)).json()).toEqual({ messageIds: ['a1'] });

    const unpinned = await patchPin(base, 'chat', { messageId: 'a1', pinned: false });
    expect(await unpinned.json()).toEqual({ messageIds: [] });
  });

  it('lists no pins for an unsaved chat and rejects bad requests', async () => {
    const base = await serve(await tempStore());

    expect(await (await fetch(`${base}/api/sessions/fresh/pins`)).json()).toEqual({ messageIds: [] });
    expect((await patchPin(base, 'fresh', { messageId: 'u1', pinned: true })).status).toBe(404);
    expect((await patchPin(base, 'fresh', { messageId: 'u1' })).status).toBe(400);
    expect((await patchPin(base, 'fresh', { messageId: '', pinned: true })).status).toBe(400);
    expect((await fetch(`${base}/api/sessions/..%2Fx/pins`)).status).toBe(400);
    expect((await fetch(`${base}/api/sessions/fresh/pins`, { method: 'DELETE' })).status).toBe(405);
  });
});

describe('pinned search scopes', () => {
  async function seeded(): Promise<WebSessionStore> {
    const store = await tempStore();

    await store.upsert({ id: 'pinned-chat', messages: [message('p1', 'user', 'auth tokens in the pinned chat')] });
    await store.setFlags('pinned-chat', { pinned: true });

    await store.upsert({
      id: 'plain-chat',
      messages: [message('q1', 'user', 'auth question'), message('r1', 'assistant', 'auth answer, kept for later')],
    });
    await store.setMessagePin('plain-chat', 'r1', true);

    return store;
  }

  it('limits matches to pinned chats, and lists every pinned chat without a query', async () => {
    const store = await seeded();

    expect(new Set((await store.search('auth', 'pinned-chats')).map((hit) => hit.id))).toEqual(new Set(['pinned-chat']));
    expect(await store.search('', 'pinned-chats')).toMatchObject([{ id: 'pinned-chat', role: 'title' }]);
  });

  it('limits matches to pinned messages, and lists every pinned message without a query', async () => {
    const store = await seeded();

    expect(await store.search('auth', 'pinned-messages')).toMatchObject([{ id: 'plain-chat', messageId: 'r1', role: 'assistant' }]);
    expect(await store.search('question', 'pinned-messages')).toEqual([]);
    expect(await store.search('', 'pinned-messages')).toMatchObject([
      { id: 'plain-chat', messageId: 'r1', snippet: 'auth answer, kept for later' },
    ]);
  });

  it('searches everything with the default scope and nothing for an empty query', async () => {
    const store = await seeded();

    expect((await store.search('auth')).length).toBe(3);
    expect(await store.search('')).toEqual([]);
  });
});
