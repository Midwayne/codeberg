import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { UIMessage, UIMessageChunk } from 'ai';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { scheduledFollowUpMessage } from '../../core/schedules/messages.js';
import { titleFromText, titleTranscript } from '../../core/title.js';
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

it('keeps a short first question as the title, without its closing punctuation or a model call', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async () => 'Model name');
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', 'why does login fail?')]);

  expect(titler).not.toHaveBeenCalled();
  expect((await sessions.meta('chat'))?.title).toBe('why does login fail');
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

it('asks for no title when the reply fails before the model answers, and names the chat on retry', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async () => 'Login redirect failure');
  let fail = true;
  runs = new SearchRuns(sessions, async () => {
    if (fail) throw new Error('provider down');

    return { stream: reply() };
  }, { titler });

  const failed = await runs.admit({ chatId: 'chat', requestId: 'r', messages: [user('u1', LONG)], selection });
  await failed.done;
  await runs.titlesSettled();

  expect(titler).not.toHaveBeenCalled();

  fail = false;
  const retried = await runs.admit({ chatId: 'chat', requestId: 'again', messages: [user('u1', LONG)],
    selection, trigger: 'regenerate-message' });
  await retried.done;
  await runs.titlesSettled();

  expect((await sessions.meta('chat'))?.title).toBe('Login redirect failure');
});

it('cancels the title of a reply that fails after the model started answering', async () => {
  const sessions = new WebSessionStore(directory);
  let signal: AbortSignal | undefined;

  // The title only ends when aborted, so settling below proves the failure cancelled it.
  const titler = vi.fn<ChatTitler>((_messages, _selection, titleSignal) => new Promise((_resolve, reject) => {
    signal = titleSignal;
    titleSignal.addEventListener('abort', () => reject(new Error('aborted')));
  }));
  runs = new SearchRuns(sessions, async () => ({ stream: new ReadableStream<UIMessageChunk>({ start(controller) {
    controller.enqueue({ type: 'start', messageId: 'answer' });
    controller.enqueue({ type: 'text-start', id: 'text' });
    controller.enqueue({ type: 'text-delta', id: 'text', delta: 'partial' });
    controller.enqueue({ type: 'error', errorText: 'provider down' });
    controller.close();
  } }) }), { titler });

  const failed = await runs.admit({ chatId: 'chat', requestId: 'r', messages: [user('u1', LONG)], selection });
  await failed.done;
  await runs.titlesSettled();

  expect(failed.record.status).toBe('failed');
  expect(signal?.aborted).toBe(true);
  expect((await sessions.meta('chat'))?.title).toBe(LONG);
});

it('keeps naming a chat whose reply the user stopped', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async () => 'Login redirect failure');
  runs = new SearchRuns(sessions, async () => ({ stream: new ReadableStream<UIMessageChunk>({ start(controller) {
    controller.enqueue({ type: 'start', messageId: 'answer' });
    controller.enqueue({ type: 'text-start', id: 'text' });
  } }) }), { titler });

  const run = await runs.admit({ chatId: 'chat', requestId: 'r', messages: [user('u1', LONG)], selection });
  await vi.waitFor(() => expect(titler).toHaveBeenCalled());
  await runs.stop('chat', run.record.id);
  await run.done;
  await runs.titlesSettled();

  expect(run.record.status).toBe('stopped');
  expect((await sessions.meta('chat'))?.title).toBe('Login redirect failure');
});

it('names the chat again when its first question is replaced', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async (messages) => `About ${titleTranscript(messages).slice(2, 12)}`);
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', LONG)]);

  // The browser replaces a chat no server run owns, e.g. after its run history was cleared.
  const record = (await sessions.load('chat'))!;
  await sessions.save({ ...record, serverRunId: undefined, messages: [] });
  await turn(sessions, [user('u2', 'how do I rotate the JWT signing key here')]);

  expect(titler).toHaveBeenCalledTimes(2);
  expect((await sessions.meta('chat'))?.title).toBe('About how do I r');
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

it('keeps a slow title when the answer is regenerated before it arrives, asking only once', async () => {
  const sessions = new WebSessionStore(directory);
  let finish: (title: string) => void = () => undefined;
  const titler = vi.fn<ChatTitler>(() => new Promise((resolve) => { finish = resolve; }));
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', LONG)], false);
  const regenerated = await runs.admit({ chatId: 'chat', requestId: 'again', messages: [user('u1', LONG)],
    selection, trigger: 'regenerate-message' });
  await regenerated.done;

  finish('Login redirect failure');
  await runs.titlesSettled();

  expect(titler).toHaveBeenCalledOnce();
  expect((await sessions.meta('chat'))?.title).toBe('Login redirect failure');
});

it('keeps a slow title when the regenerated answer fails before it arrives', async () => {
  const sessions = new WebSessionStore(directory);
  let finish: (title: string) => void = () => undefined;
  const titler = vi.fn<ChatTitler>(() => new Promise((resolve) => { finish = resolve; }));
  let fail = false;
  runs = new SearchRuns(sessions, async () => {
    if (fail) throw new Error('provider down');

    return { stream: reply() };
  }, { titler });

  await turn(sessions, [user('u1', LONG)], false);

  fail = true;
  const regenerated = await runs.admit({ chatId: 'chat', requestId: 'again', messages: [user('u1', LONG)],
    selection, trigger: 'regenerate-message' });
  await regenerated.done;

  finish('Login redirect failure');
  await runs.titlesSettled();

  expect(regenerated.record.status).toBe('failed');
  expect((await sessions.meta('chat'))?.title).toBe('Login redirect failure');
});

it('does not count scheduled follow-ups as questions', async () => {
  const sessions = new WebSessionStore(directory);
  const titler = vi.fn<ChatTitler>(async (messages) => `About ${titleTranscript(messages).split('\n').length} questions`);
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  let history = await turn(sessions, [user('u1', LONG)]);
  history = await turn(sessions, [...history, user('u2', 'and logout?')]);
  history = await turn(sessions, [...history, scheduledFollowUpMessage('s1', 'schedule', 'check the deploy again')]);
  expect(titler).toHaveBeenCalledOnce();

  await turn(sessions, [...history, user('u3', 'now fix both')]);

  expect(titler).toHaveBeenCalledTimes(2);
  expect((await sessions.meta('chat'))?.title).toBe('About 3 questions');
});

it('does not retry a failed title on a scheduled follow-up turn', async () => {
  const sessions = new WebSessionStore(directory);
  const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
  const titler = vi.fn<ChatTitler>(async () => { throw new Error('offline'); });
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  const history = await turn(sessions, [user('u1', LONG)]);
  await turn(sessions, [...history, scheduledFollowUpMessage('s1', 'schedule', 'check the deploy again')]);

  expect(titler).toHaveBeenCalledOnce();
  error.mockRestore();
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
  expect((await sessions.meta('chat'))?.title).not.toBe('Login redirect failure');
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

it('notes a timed-out title as a warning, not an error', async () => {
  const sessions = new WebSessionStore(directory);
  const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
  const titler = vi.fn<ChatTitler>(async () => { throw new DOMException('chat title timed out', 'TimeoutError'); });
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  await turn(sessions, [user('u1', LONG)]);

  expect(warn).toHaveBeenCalledOnce();
  expect(error).not.toHaveBeenCalled();
  error.mockRestore();
  warn.mockRestore();
});

it('cancels the title when the reply cannot be saved', async () => {
  const sessions = new WebSessionStore(directory);
  const error = vi.spyOn(console, 'error').mockImplementation(() => undefined);
  let signal: AbortSignal | undefined;
  const titler = vi.fn<ChatTitler>((_messages, _selection, titleSignal) => new Promise((_resolve, reject) => {
    signal = titleSignal;
    titleSignal.addEventListener('abort', () => reject(new Error('aborted')));
  }));
  runs = new SearchRuns(sessions, async () => ({ stream: reply() }), { titler });

  const upsert = sessions.upsert.bind(sessions);
  vi.spyOn(sessions, 'upsert').mockImplementation(async (input) => {
    if (input.responded) throw new Error('disk full');

    return upsert(input);
  });

  await turn(sessions, [user('u1', LONG)], false);
  await runs.titlesSettled();

  expect(signal?.aborted).toBe(true);
  error.mockRestore();
});
