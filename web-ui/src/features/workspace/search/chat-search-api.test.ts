import { describe, expect, it, vi } from 'vitest';
import type { UIMessage } from 'ai';

import { rankChatResults, searchChats, type ChatSearchResult } from './chat-search-api';

describe('rankChatResults', () => {
  it('puts live current-chat answers before its prompts and other archived chats', () => {
    const messages = [
      { id: 'q', role: 'user', parts: [{ type: 'text', text: 'Where is cache refresh?' }] },
      { id: 'a', role: 'assistant', parts: [{ type: 'text', text: 'Cache refresh happens here.' }] },
    ] as UIMessage[];
    const saved: ChatSearchResult[] = [{ id: 'old', title: 'Archived chat', role: 'assistant', messageId: 'a2', snippet: 'Cache refresh is automatic', pinned: false, archived: true, updatedAt: 1 }];
    const { current, others } = rankChatResults('cache refresh', 'now', 'Active chat', messages, saved);
    expect(current.map((hit) => hit.messageId)).toEqual(['a', 'q']);
    expect(others).toEqual(saved);
    expect(rankChatResults('cache refresh', 'now', 'Active chat', messages, saved, { archived: true, pinned: true }).current[0]).toMatchObject({ archived: true, pinned: true });
    expect(rankChatResults('', 'now', 'Active chat', messages, saved)).toEqual({ current: [], others: [] });
  });
});

describe('pinned search scopes', () => {
  const hit = (id: string): ChatSearchResult => ({
    id, title: id, role: 'assistant', messageId: `${id}-m`, snippet: 'pinned', pinned: false, archived: false, updatedAt: 1,
  });

  it('take this chat\'s results from the server, even with an empty query', () => {
    const live = [{ id: 'q', role: 'user', parts: [{ type: 'text', text: 'pinned' }] }] as UIMessage[];

    const { current, others } = rankChatResults('', 'now', 'Active chat', live, [hit('now'), hit('old')], undefined, 'pinned-messages');

    expect(current).toEqual([hit('now')]);
    expect(others).toEqual([hit('old')]);
  });

  it('send the scope only when it narrows the search', async () => {
    const api = vi.fn(async () => Response.json([]));
    const signal = new AbortController().signal;

    await searchChats(' auth ', signal, api as typeof fetch);
    await searchChats('', signal, api as typeof fetch, 'pinned-chats');

    expect(api.mock.calls.map((call) => (call as unknown as [string])[0])).toEqual([
      '/api/chat-search?q=auth',
      '/api/chat-search?q=&scope=pinned-chats',
    ]);
  });
});
