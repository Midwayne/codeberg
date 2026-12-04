import type { UIMessage } from 'ai';

import { jsonInit, readJson } from './http';

type PinsResponse = { messageIds: string[] };

function pinsUrl(sessionId: string): string {
  return `/api/sessions/${encodeURIComponent(sessionId)}/pins`;
}

/** The chat's pinned message ids; an unsaved chat has none. */
export async function loadMessagePins(api: typeof fetch, sessionId: string, signal?: AbortSignal): Promise<string[]> {
  const response = await api(pinsUrl(sessionId), { cache: 'no-store', signal });

  return (await readJson<PinsResponse>(response)).messageIds;
}

/** Pins or unpins one message and returns the chat's pinned ids as saved. */
export async function saveMessagePin(
  api: typeof fetch,
  sessionId: string,
  messageId: string,
  pinned: boolean,
): Promise<string[]> {
  const response = await api(pinsUrl(sessionId), jsonInit('PATCH', { messageId, pinned }));

  return (await readJson<PinsResponse>(response, 'Could not update the pin')).messageIds;
}

/** Pinned messages still in the transcript, in transcript order. */
export function pinnedInOrder(messages: UIMessage[], ids: readonly string[]): UIMessage[] {
  if (ids.length === 0) return [];

  const pinned = new Set(ids);

  return messages.filter((message) => message.id && pinned.has(message.id));
}

/** One line of plain text for a pinned message's entry in the list. */
export function pinPreview(message: UIMessage): string {
  const text = message.parts
    .flatMap((part) => (part.type === 'text' ? [part.text] : []))
    .join(' ')
    .replace(/^\s{0,3}(?:#{1,6}|>)\s+/gm, '')
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/\*\*|~~|`/g, '')
    .replace(/\s+/g, ' ')
    .trim();

  return text || (message.role === 'user' ? 'Your message' : 'Reply without text');
}
