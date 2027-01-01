import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { UIMessage, UIMessageChunk } from 'ai';
import { expect, it } from 'vitest';

import { WebSessionStore } from '../sessions/store.js';
import { persistenceChunks, saveRunSession } from './persistence.js';
import type { SearchRun } from './types.js';

it('batches only consecutive plain deltas of the same kind and part without changing replay cursors', () => {
  const text = { type: 'text-delta', id: 'a', delta: 'one' } as const;
  const reasoning = { type: 'reasoning-delta', id: 'a', delta: 'why' } as const;
  const metadata = { ...text, providerMetadata: { source: { index: 1 } } };
  const events: UIMessageChunk[] = [
    text,
    { ...text, delta: ' two' },
    metadata,
    text,
    { ...text, id: 'b' },
    text,
    reasoning,
    { ...reasoning, delta: '?' },
    { type: 'error', errorText: 'disconnected' },
    reasoning,
  ];
  const original = structuredClone(events);

  expect([...persistenceChunks(events)]).toEqual([
    { ...text, delta: 'one two' },
    metadata,
    text,
    { ...text, id: 'b' },
    text,
    { ...reasoning, delta: 'why?' },
    { type: 'error', errorText: 'disconnected' },
    reasoning,
  ]);
  expect(events).toEqual(original);
});

it('leaves updatedAt unchanged when stored message keys match in another order', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'codeberg-save-order-'));
  const store = new WebSessionStore(directory);

  try {
    const user: UIMessage = {
      id: 'u1',
      role: 'user',
      parts: [{ type: 'text', text: 'Hi' }],
    };

    const sortedAssistant = {
      id: 'a1',
      parts: [
        { type: 'step-start' },
        { id: 'demo-0', state: 'done', text: 'Thinking', type: 'reasoning' },
        { state: 'done', text: 'Hello', type: 'text' },
      ],
      role: 'assistant',
    } as unknown as UIMessage;

    await store.save({
      id: 'chat',
      title: 'Greeting',
      createdAt: 1,
      updatedAt: 42,
      serverRunId: 'run-1',
      messages: [user, sortedAssistant],
    });

    const run = {
      record: { id: 'run-1', chatId: 'chat' },
      journal: { history: async () => [user] },
      events: [
        { type: 'start', messageId: 'a1' },
        { type: 'start-step' },
        { type: 'reasoning-start', id: 'demo-0' },
        { type: 'reasoning-delta', id: 'demo-0', delta: 'Thinking' },
        { type: 'reasoning-end', id: 'demo-0' },
        { type: 'text-start', id: 't1' },
        { type: 'text-delta', id: 't1', delta: 'Hello' },
        { type: 'text-end', id: 't1' },
        { type: 'finish-step' },
        { type: 'finish' },
      ],
    } as unknown as SearchRun;

    await saveRunSession(store, run);

    const after = await store.load('chat');
    expect(after?.updatedAt).toBe(42);
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});
