import type { UIMessage } from 'ai';
import { describe, expect, it } from 'vitest';

import { messageSearchHits, pinnedMessageHits } from './session-search.js';

describe('messageSearchHits', () => {
  it('returns message ids and compact text excerpts, excluding tool payloads', () => {
    const messages = [
      { id: 'q', role: 'user', parts: [{ type: 'text', text: 'How do we refresh tokens?' }] },
      {
        id: 'a',
        role: 'assistant',
        parts: [
          { type: 'text', text: 'Tokens refresh automatically.' },
          {
            type: 'dynamic-tool',
            toolName: 'lookup',
            state: 'output-available',
            toolCallId: 't',
            input: {},
            output: 'secret token',
          },
        ],
      },
    ] as UIMessage[];

    expect(messageSearchHits(messages, 'TOKENS')).toEqual([
      { messageId: 'q', role: 'user', snippet: 'How do we refresh tokens?' },
      { messageId: 'a', role: 'assistant', snippet: 'Tokens refresh automatically.' },
    ]);
    expect(messageSearchHits(messages, 'secret')).toEqual([]);
  });
});

it('searches only pinned content and keeps original positions for fallback ids', () => {
  const messages: UIMessage[] = [
    {
      id: 'other',
      role: 'user',
      get parts(): UIMessage['parts'] {
        throw new Error('Read unpinned content');
      },
    },
    { id: '', role: 'assistant', parts: [{ type: 'text', text: 'First result' }] },
    { id: 'next', role: 'user', parts: [{ type: 'text', text: 'Second result' }] },
  ];

  expect(pinnedMessageHits(messages, ['next', 'assistant-1'], ' RESULT ')).toEqual([
    { messageId: 'assistant-1', role: 'assistant', snippet: 'First result' },
    { messageId: 'next', role: 'user', snippet: 'Second result' },
  ]);
});
