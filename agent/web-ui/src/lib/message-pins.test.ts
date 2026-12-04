import type { UIMessage } from 'ai';
import { describe, expect, it, vi } from 'vitest';

import { loadMessagePins, pinPreview, pinnedInOrder, saveMessagePin } from './message-pins';

function message(id: string, role: 'user' | 'assistant', text: string): UIMessage {
  return { id, role, parts: [{ type: 'text', text }] };
}

const transcript = [message('u1', 'user', 'First'), message('a1', 'assistant', 'Reply'), message('u2', 'user', 'Second')];

describe('message pin requests', () => {
  it('loads and saves pins on the chat pins resource', async () => {
    const api = vi.fn(async () => Response.json({ messageIds: ['a1'] }));

    expect(await loadMessagePins(api as typeof fetch, 'chat 1')).toEqual(['a1']);
    expect(await saveMessagePin(api as typeof fetch, 'chat 1', 'a1', true)).toEqual(['a1']);

    const [url, init] = api.mock.calls[1] as unknown as [string, RequestInit];
    expect(url).toBe('/api/sessions/chat%201/pins');
    expect(init.method).toBe('PATCH');
    expect(JSON.parse(String(init.body))).toEqual({ messageId: 'a1', pinned: true });
  });

  it('throws when the server refuses a pin, so the toggle can roll back', async () => {
    const api = vi.fn(async () => new Response('message not found', { status: 404 }));

    await expect(saveMessagePin(api as typeof fetch, 'chat', 'gone', true)).rejects.toThrow('message not found');
  });
});

describe('pinnedInOrder', () => {
  it('lists pins in transcript order and skips messages no longer in the chat', () => {
    expect(pinnedInOrder(transcript, ['u2', 'gone', 'u1']).map((m) => m.id)).toEqual(['u1', 'u2']);
  });
});

describe('pinPreview', () => {
  it('joins text on one line and names messages without text', () => {
    expect(pinPreview(message('u', 'user', '  Line one\n\nline two '))).toBe('Line one line two');
    expect(pinPreview({ id: 'a', role: 'assistant', parts: [] })).toBe('Reply without text');
  });

  it('drops inline markdown but keeps identifiers intact', () => {
    const text = '## Answer\nChunking lives in **`core/src/chunk/`**; see [`cberg_chunker_open`](core/chunker.c) and `__init__`.';

    expect(pinPreview(message('a', 'assistant', text))).toBe('Answer Chunking lives in core/src/chunk/; see cberg_chunker_open and __init__.');
  });
});
