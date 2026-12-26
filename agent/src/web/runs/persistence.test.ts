import type { UIMessageChunk } from 'ai';
import { expect, it } from 'vitest';

import { persistenceChunks } from './persistence.js';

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
