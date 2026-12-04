import { pinnedMessageHits } from '../../core/session-search.js';
import { summaryOf, type WebSessionMeta } from './meta.js';
import type { WebSessionRecord, WebSessionSearchResult } from './records.js';

/** What a chat search looks through: everything, only pinned chats, or only pinned messages. */
export type ChatSearchScope = 'all' | 'pinned-chats' | 'pinned-messages';

const SCOPES: readonly ChatSearchScope[] = ['all', 'pinned-chats', 'pinned-messages'];

/** The scope a request asked for; absent means all, and an unknown value is undefined. */
export function readSearchScope(value: string | null): ChatSearchScope | undefined {
  if (value === null || value === '') return 'all';

  return SCOPES.find((scope) => scope === value);
}

/** Pinned chats as title results, so an empty query in that scope lists them all. */
export function pinnedChatTitles(metas: WebSessionMeta[]): WebSessionSearchResult[] {
  return metas
    .filter((meta) => meta.pinned)
    .map((meta) => ({ ...summaryOf(meta), role: 'title' as const, snippet: meta.title }));
}

/**
 * Pinned messages, matching `query` when one is given, newest chats first. Only chats whose
 * metadata lists pins are read, one at a time.
 */
export async function searchPinnedMessages(
  metas: WebSessionMeta[],
  query: string,
  load: (id: string) => Promise<WebSessionRecord | null>,
  limit: number,
): Promise<WebSessionSearchResult[]> {
  const results: WebSessionSearchResult[] = [];

  for (const meta of metas) {
    if (!meta.pinnedMessageIds?.length) continue;

    const record = await load(meta.id);
    if (!record) continue;

    for (const hit of pinnedMessageHits(record.messages, record.pinnedMessageIds ?? [], query)) {
      results.push({ ...summaryOf(meta), ...hit });

      if (results.length >= limit) return results;
    }
  }

  return results;
}
