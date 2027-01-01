import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';
import { runId } from './admission.js';
import { RunJournal } from './journal.js';
import { SearchRuns } from './manager.js';
import { WebSessionStore } from '../sessions/store.js';
import type { ChatGenerator, RunInput, SearchRun } from './types.js';

function deferred<T = void>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });

  return { promise, resolve, reject };
}

async function readStream(runs: SearchRuns, run: SearchRun) {
  const events = [];
  const reader = runs.stream(run, 0).getReader();

  while (true) {
    const next = await reader.read();
    if (next.done) return events;
    events.push(next.value);
  }
}

it('remembers Stop arriving before admission and never executes that request later', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'codeberg-stop-admission-'));
  const generate = vi.fn<ChatGenerator>(async () => ({ stream: new ReadableStream({ start(controller) {
    controller.enqueue({ type: 'finish' as const });
    controller.close();
  } }) }));
  const runs = new SearchRuns(new WebSessionStore(directory), generate);

  try {
    await runs.stop('chat', 'request', true);

    await expect(runs.admit({ chatId: 'chat', requestId: 'request',
      messages: [{ id: 'user', role: 'user', parts: [{ type: 'text', text: 'Find auth' }] }],
    })).rejects.toMatchObject({ status: 409 });
    expect(generate).not.toHaveBeenCalled();
    expect(runs.busy).toBe(false);

    const next = await runs.admit({ chatId: 'chat', requestId: 'new-request',
      messages: [{ id: 'next-user', role: 'user', parts: [{ type: 'text', text: 'Try another route' }] }],
    });
    await next.done;
    expect(generate).toHaveBeenCalledOnce();
  } finally {
    await runs.close();
    await rm(directory, { recursive: true, force: true });
  }
});

it('confirms Stop when cancellation rejects an admission already validating history', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'codeberg-stop-validating-'));
  const sessions = new WebSessionStore(directory);
  const generate = vi.fn<ChatGenerator>();
  const runs = new SearchRuns(sessions, generate);
  await runs.initialize();
  const validation = deferred<null>();
  const load = vi.spyOn(sessions, 'meta').mockImplementationOnce(async () => validation.promise);
  const admission = runs.admit({ chatId: 'chat', requestId: 'request',
    messages: [{ id: 'user', role: 'user', parts: [{ type: 'text', text: 'Find auth' }] }],
  }).catch((error: unknown) => error);

  try {
    await vi.waitFor(() => expect(load).toHaveBeenCalledOnce());
    const stopping = runs.stop('chat', 'request', true);
    validation.resolve(null);

    await stopping;
    expect(await admission).toMatchObject({ status: 409 });
    expect(generate).not.toHaveBeenCalled();
    expect(runs.busy).toBe(false);
  } finally {
    validation.resolve(null);
    await admission;
    load.mockRestore();
    await runs.close();
    await rm(directory, { recursive: true, force: true });
  }
});

it.each([
  { label: 'journal save by requestId', phase: 'journal', byRequest: true },
  { label: 'session save by requestId', phase: 'session', byRequest: true },
  { label: 'session save by runId', phase: 'session', byRequest: false },
] as const)('honors Stop during initial publication ($label) without calling generate', async ({ phase, byRequest }) => {
  const directory = await mkdtemp(join(tmpdir(), 'codeberg-stop-publish-'));
  const sessions = new WebSessionStore(directory);
  const generate = vi.fn<ChatGenerator>(async () => ({ stream: new ReadableStream({ start(controller) {
    controller.enqueue({ type: 'finish' as const });
    controller.close();
  } }) }));
  const runs = new SearchRuns(sessions, generate);
  const input: RunInput = {
    chatId: 'chat',
    requestId: 'request',
    messages: [{ id: 'user', role: 'user', parts: [{ type: 'text', text: 'Find auth' }] }],
  };

  const gate = deferred<void>();
  const originalCreate = RunJournal.prototype.create;
  const originalUpsert = sessions.upsert.bind(sessions);
  const spy = phase === 'journal'
    ? vi.spyOn(RunJournal.prototype, 'create').mockImplementationOnce(async function (this: RunJournal, record) {
      await gate.promise;
      await originalCreate.call(this, record);
    })
    : vi.spyOn(sessions, 'upsert').mockImplementationOnce(async (record) => {
      await gate.promise;
      return originalUpsert(record);
    });

  const admission = runs.admit(input);
  let restarted: SearchRuns | undefined;

  try {
    await vi.waitFor(() => expect(spy).toHaveBeenCalledOnce());

    const targetId = byRequest ? input.requestId : runId(input.chatId, input.requestId);
    const stopping = runs.stop(input.chatId, targetId, byRequest);
    const reconnect = runs.findRequest(input.chatId, input.requestId);

    gate.resolve();

    const [run, reconnected] = await Promise.all([admission, reconnect, stopping]);

    expect(generate).not.toHaveBeenCalled();
    expect(run.record.status).toBe('stopped');
    expect(reconnected?.record.id).toBe(run.record.id);
    expect(await readStream(runs, run)).toEqual([{ type: 'abort', reason: 'Stopped by user' }]);
    expect(runs.busy).toBe(false);

    const retry = await runs.admit(input);
    expect(retry.record.id).toBe(run.record.id);
    expect(await readStream(runs, retry)).toEqual([{ type: 'abort', reason: 'Stopped by user' }]);
    expect(generate).not.toHaveBeenCalled();

    restarted = new SearchRuns(sessions, generate);
    const loaded = await restarted.findRequest(input.chatId, input.requestId);
    expect(loaded?.record.status).toBe('stopped');
    expect(await readStream(restarted, loaded!)).toEqual([{ type: 'abort', reason: 'Stopped by user' }]);
    expect(generate).not.toHaveBeenCalled();

    const followUp = await restarted.admit({
      chatId: input.chatId,
      requestId: 'follow-up',
      messages: [
        ...input.messages,
        { id: 'user-2', role: 'user', parts: [{ type: 'text', text: 'Try again' }] },
      ],
    });
    await followUp.done;
    expect(generate).toHaveBeenCalledOnce();
  } finally {
    gate.resolve();
    await admission.catch(() => undefined);
    spy.mockRestore();
    await runs.close();
    await restarted?.close();
    await rm(directory, { recursive: true, force: true });
  }
});

it('remembers Stop by requestId when a pending initial save fails', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'codeberg-stop-publish-fail-'));
  const sessions = new WebSessionStore(directory);
  const generate = vi.fn<ChatGenerator>();
  const runs = new SearchRuns(sessions, generate);
  const input: RunInput = {
    chatId: 'chat',
    requestId: 'request',
    messages: [{ id: 'user', role: 'user', parts: [{ type: 'text', text: 'Find auth' }] }],
  };

  const gate = deferred<void>();
  const spy = vi.spyOn(sessions, 'upsert').mockImplementationOnce(async () => {
    await gate.promise;
    throw new Error('disk unavailable');
  });

  const admission = runs.admit(input).catch((error: unknown) => error);

  try {
    await vi.waitFor(() => expect(spy).toHaveBeenCalledOnce());

    const stopping = runs.stop(input.chatId, input.requestId, true);
    gate.resolve();

    await stopping;
    expect(await admission).toMatchObject({ message: 'disk unavailable' });
    expect(await runs.findRequest(input.chatId, input.requestId)).toBeUndefined();
    expect(generate).not.toHaveBeenCalled();
    expect(runs.busy).toBe(false);

    await expect(runs.admit(input)).rejects.toMatchObject({ status: 409 });
    expect(generate).not.toHaveBeenCalled();
  } finally {
    gate.resolve();
    await admission;
    spy.mockRestore();
    await runs.close();
    await rm(directory, { recursive: true, force: true });
  }
});

it('honors Stop arriving while execution loads journal history before calling generate', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'codeberg-stop-history-'));
  const sessions = new WebSessionStore(directory);
  const generate = vi.fn<ChatGenerator>();
  const runs = new SearchRuns(sessions, generate);
  const input: RunInput = {
    chatId: 'chat',
    requestId: 'request',
    messages: [{ id: 'user', role: 'user', parts: [{ type: 'text', text: 'Find auth' }] }],
  };

  const gate = deferred<void>();
  const originalHistory = RunJournal.prototype.history;
  const spy = vi.spyOn(RunJournal.prototype, 'history').mockImplementationOnce(async function (this: RunJournal, record) {
    await gate.promise;
    return originalHistory.call(this, record);
  });

  try {
    const run = await runs.admit(input);
    await vi.waitFor(() => expect(spy).toHaveBeenCalledOnce());

    const stopping = runs.stop(input.chatId, run.record.id, false);
    gate.resolve();
    await stopping;

    expect(generate).not.toHaveBeenCalled();
    expect(run.record.status).toBe('stopped');
    expect(await readStream(runs, run)).toEqual([{ type: 'abort', reason: 'Stopped by user' }]);
  } finally {
    gate.resolve();
    spy.mockRestore();
    await runs.close();
    await rm(directory, { recursive: true, force: true });
  }
});
