import type { UIMessage } from 'ai';

import { messageSearchHits } from '@agent/core/session-search.js';

export interface ChatSearchResult {
  id: string;
  title: string;
  role: 'assistant' | 'user' | 'title';
  messageId?: string;
  snippet: string;
  archived: boolean;
  pinned: boolean;
  updatedAt: number;
}

/** What a search looks through; mirrors the server's scopes. */
export type ChatSearchScope = 'all' | 'pinned-chats' | 'pinned-messages';

export function rankChatResults(
  query: string,
  currentId: string,
  currentTitle: string,
  currentMessages: readonly UIMessage[],
  saved: readonly ChatSearchResult[],
  currentFlags: Pick<ChatSearchResult, 'archived' | 'pinned'> = { archived: false, pinned: false },
  scope: ChatSearchScope = 'all',
): { current: ChatSearchResult[]; others: ChatSearchResult[] } {
  // Pins live in the saved chat, so pinned scopes take every result, this chat's included, from the server.
  if (scope !== 'all') {
    return { current: saved.filter((hit) => hit.id === currentId), others: saved.filter((hit) => hit.id !== currentId) };
  }

  if (!query.trim()) return { current: [], others: [] };
  const local = messageSearchHits(currentMessages, query).map((hit) => ({
    id: currentId,
    title: currentTitle,
    ...currentFlags,
    updatedAt: Date.now(),
    ...hit,
  }));
  const current = [
    ...local.filter((hit) => hit.role === 'assistant').reverse(),
    ...local.filter((hit) => hit.role === 'user').reverse(),
    ...(currentTitle.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())
      ? [
          {
            id: currentId,
            title: currentTitle,
            role: 'title' as const,
            snippet: currentTitle,
            ...currentFlags,
            updatedAt: Date.now(),
          },
        ]
      : []),
  ];
  return { current, others: saved.filter((hit) => hit.id !== currentId) };
}

export async function searchChats(
  query: string,
  signal: AbortSignal,
  fetcher: typeof fetch = fetch,
  scope: ChatSearchScope = 'all',
): Promise<ChatSearchResult[]> {
  const scoped = scope === 'all' ? '' : `&scope=${scope}`;
  const response = await fetcher(`/api/chat-search?q=${encodeURIComponent(query.trim())}${scoped}`, { signal });
  if (!response.ok) throw new Error(`Search failed (${response.status})`);
  return response.json() as Promise<ChatSearchResult[]>;
}
