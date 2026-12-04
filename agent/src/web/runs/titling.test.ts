import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { UIMessage, UIMessageChunk } from 'ai';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { WebSessionStore } from '../sessions/store.js';
import { SearchRuns } from './manager.js';
import type { ChatTitler } from './titling.js';

const selection = { key: 'test:model', effort: 'provider-default' as const, model: 'test:model', contextWindow: 8_000 };

let directory: string;
let runs: SearchRuns | undefined;

beforeEach(async () => {
  directory = await mkdtemp(join(tmpdir(), 'codeberg-titling-'));
});

afterEach(async () => {
  await runs?.close();
  runs = undefined;
  await rm(directory, { recursive: true, force: true });
});

function reply(): ReadableStream<UIMessageChunk> {
  return new ReadableStream({ start(controller) {
    controller.enqueue({ type: 'start', messageId: crypto.randomUUID() });
    controller.enqueue({ type: 'text-start', id: 'text' });
    controller.enqueue({ type: 'text-delta', id: 'text', delta: 'answer' });
    controller.enqueue({ type: 'text-end', id: 'text' });
    controller.enqueue({ type: 'finish' });
    controller.close();
  } });
}

const LONG = 'why does the login page fail after the SSO redirect';

function user(id: string, text: string): UIMessage {
  return { id, role: 'user', parts: [{ type: 'text', text }] };
}

async function turn(sessions: WebSessionStore, messages: UIMessage[]) {
  const run = await runs!.admit({ chatId: 'chat', requestId: crypto.randomUUID(), messages, selection });
  await run.done;

  return (await sessions.load('chat'))!.messages;
}

it('names the chat on its first and third turns and saves the title with the reply', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async (messages) => `Title after ${messages.length} messages`);
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  let history = await turn(sessions, [user('u1', LONG)]);
  expect((await sessions.meta('chat'))?.title).toBe('Title after 1 messages');

  history = await turn(sessions, [...history, user('u2', 'and logout?')]);
  expect(titler).toHaveBeenCalledOnce();

  await turn(sessions, [...history, user('u3', 'now fix both')]);
  expect(titler).toHaveBeenCalledTimes(2);
  expect((await sessions.meta('chat'))?.title).toBe('Title after 5 messages');
});

it('keeps a title the user chose', async () => {
  const sessions = new WebSessionStore(directory);
  await sessions.upsert({ id: 'chat', messages: [] });
  await sessions.rename('chat', 'My name');

  const titler = vi.fn<ChatTitler>(async () => 'Model name');
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', LONG)]);

  expect(titler).not.toHaveBeenCalled();
  expect((await sessions.meta('chat'))?.title).toBe('My name');
});

it('keeps the current title when naming fails', async () => {
  const sessions = new WebSessionStore(directory);
  const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler: async () => { throw new Error('offline'); } });

  await turn(sessions, [user('u1', LONG)]);

  expect((await sessions.meta('chat'))?.title).toBe('New chat');
  expect((await sessions.load('chat'))?.messages).toHaveLength(2);
  error.mockRestore();
});

it('keeps a short first question as the title without asking a model', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async () => 'Model name');
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', 'why does login fail?')]);

  expect(titler).not.toHaveBeenCalled();
});
