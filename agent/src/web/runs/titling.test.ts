import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { UIMessage, UIMessageChunk } from 'ai';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { titleFromText } from '../../core/title.js';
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

/** Runs one turn; unless `settle` is false, also waits for its title to be saved or dropped. */
async function turn(sessions: WebSessionStore, messages: UIMessage[], settle = true) {
  const run = await runs!.admit({ chatId: 'chat', requestId: crypto.randomUUID(), messages, selection });
  await run.done;
  if (settle) await runs!.titlesSettled();

  return (await sessions.load('chat'))!.messages;
}

it('names the chat on its first and third turns', async () => {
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

it('keeps the first question as the title when naming fails', async () => {
  const sessions = new WebSessionStore(directory);
  const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler: async () => { throw new Error('offline'); } });

  await turn(sessions, [user('u1', LONG)]);

  expect((await sessions.meta('chat'))?.title).toBe(titleFromText(LONG));
  expect((await sessions.load('chat'))?.messages).toHaveLength(2);
  error.mockRestore();
});

it('keeps a short first question as the title without asking a model', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async () => 'Model name');
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', 'why does login fail?')]);

  expect(titler).not.toHaveBeenCalled();
  expect((await sessions.meta('chat'))?.title).toBe('why does login fail?');
});

it('saves the reply without waiting for a slow title, then applies the title', async () => {
  const sessions = new WebSessionStore(directory);
  let finish: (title: string) => void = () => undefined;
  const titler = vi.fn<ChatTitler>(() => new Promise((resolve) => { finish = resolve; }));
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', LONG)], false);
  expect((await sessions.meta('chat'))?.title).toBe(LONG);

  finish('Login redirect failure');
  await vi.waitFor(async () => expect((await sessions.meta('chat'))?.title).toBe('Login redirect failure'));
});

it('saves a failed reply at once and still names the chat', async () => {
  const sessions = new WebSessionStore(directory);
  let signal: AbortSignal | undefined;
  let finish: (title: string) => void = () => undefined;
  const titler = vi.fn<ChatTitler>((_messages, _selection, titleSignal) => {
    signal = titleSignal;

    return new Promise((resolve) => { finish = resolve; });
  });
  runs = new SearchRuns(sessions, async () => { throw new Error('provider down'); }, { titler });

  const started = Date.now();
  const run = await runs.admit({ chatId: 'chat', requestId: 'r', messages: [user('u1', LONG)], selection });
  await run.done;

  // A failed reply is saved at once, and the failure does not cancel the title.
  expect(Date.now() - started).toBeLessThan(1_000);
  await vi.waitFor(() => expect(signal).toBeDefined());
  expect(signal?.aborted).toBe(false);

  finish('Login redirect failure');
  await vi.waitFor(async () => expect((await sessions.meta('chat'))?.title).toBe('Login redirect failure'));
});

it('leaves branches and attachment-only questions to their own titles', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async () => 'Model name');
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await sessions.upsert({ id: 'chat', title: 'Source (branch)', parentId: 'source', messages: [] });
  await turn(sessions, [user('u1', LONG)]);

  const screenshot: UIMessage = { id: 'f', role: 'user',
    parts: [{ type: 'file', mediaType: 'image/png', url: 'data:image/png;base64,AA==' }] };
  await runs.admit({ chatId: 'other', requestId: 'r', messages: [screenshot], selection }).then((run) => run.done);
  await runs.titlesSettled();

  expect(titler).not.toHaveBeenCalled();
  expect((await sessions.meta('chat'))?.title).toBe('Source (branch)');
});

it('drops a late title once a newer turn has started', async () => {
  const sessions = new WebSessionStore(directory);
  let finish: (title: string) => void = () => undefined;
  const titler = vi.fn<ChatTitler>(() => new Promise((resolve) => { finish = resolve; }));
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  const history = await turn(sessions, [user('u1', LONG)], false);
  await turn(sessions, [...history, user('u2', 'and logout?')], false);

  finish('Stale title');
  await new Promise((resolve) => setTimeout(resolve, 50));

  expect((await sessions.meta('chat'))?.title).toBe(LONG);
});

it('asks for one title per turn when an answer is regenerated', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async () => 'Login redirect failure');
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', LONG)]);
  const regenerated = await runs!.admit({ chatId: 'chat', requestId: 'again', messages: [user('u1', LONG)],
    selection, trigger: 'regenerate-message' });
  await regenerated.done;
  await runs!.titlesSettled();

  expect(regenerated.record.status).toBe('completed');
  expect(titler).toHaveBeenCalledOnce();
});

it('aborts and waits for pending titles when the runs close', async () => {
  const sessions = new WebSessionStore(directory);
  let signal: AbortSignal | undefined;
  const titler = vi.fn<ChatTitler>((_messages, _selection, titleSignal) => new Promise((_resolve, reject) => {
    signal = titleSignal;
    titleSignal.addEventListener('abort', () => reject(new Error('aborted')));
  }));
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', LONG)], false);
  await runs.close();
  runs = undefined;

  expect(signal?.aborted).toBe(true);
  expect((await sessions.meta('chat'))?.title).toBe(LONG);
});

it('asks again on a regenerated turn when the first title failed', async () => {
  const sessions = new WebSessionStore(directory);
  const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
  const titler = vi.fn<ChatTitler>()
    .mockRejectedValueOnce(new Error('offline'))
    .mockResolvedValueOnce('Login redirect failure');
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', LONG)]);
  const regenerated = await runs.admit({ chatId: 'chat', requestId: 'again', messages: [user('u1', LONG)],
    selection, trigger: 'regenerate-message' });
  await regenerated.done;
  await runs.titlesSettled();

  expect(titler).toHaveBeenCalledTimes(2);
  expect((await sessions.meta('chat'))?.title).toBe('Login redirect failure');
  error.mockRestore();
});

it('keeps an attachment-first chat untitled by the model on its third question', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async () => 'Model name');
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });
  const screenshot: UIMessage = { id: 'f', role: 'user',
    parts: [{ type: 'file', mediaType: 'image/png', url: 'data:image/png;base64,AA==' }] };

  let history = await turn(sessions, [screenshot]);
  history = await turn(sessions, [...history, user('u2', LONG)]);
  await turn(sessions, [...history, user('u3', 'now fix both of them please')]);

  expect(titler).not.toHaveBeenCalled();
});
