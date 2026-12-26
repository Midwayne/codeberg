import type { UIMessage } from 'ai';

/** Only conversational text is indexed; tool payloads and reasoning stay out of search. */
export interface MessageSearchHit {
  messageId: string;
  role: 'assistant' | 'user';
  snippet: string;
}

export function messageSearchHits(
  messages: readonly UIMessage[],
  query: string,
  pinned?: ReadonlySet<string>,
): MessageSearchHit[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return [];

  const hits: MessageSearchHit[] = [];
  for (const [index, message] of messages.entries()) {
    if (message.role !== 'user' && message.role !== 'assistant') continue;

    const messageId = message.id || `${message.role}-${index}`;
    if (pinned && !pinned.has(messageId)) continue;

    const text = message.parts
      .filter(
        (part): part is Extract<UIMessage['parts'][number], { type: 'text' }> =>
          part.type === 'text',
      )
      .map((part) => part.text)
      .join(' ');

    const at = text.toLocaleLowerCase().indexOf(needle);
    if (at < 0) continue;

    const start = Math.max(0, at - 55);
    const end = Math.min(text.length, at + needle.length + 95);
    hits.push({
      messageId,
      role: message.role,
      snippet: `${start ? '…' : ''}${text.slice(start, end).replace(/\s+/g, ' ').trim()}${end < text.length ? '…' : ''}`,
    });
  }

  return hits;
}

const PREVIEW_LENGTH = 150;

/**
 * Hits for the pinned messages only. With a query, the pinned messages that match it;
 * without one, every pinned message with the start of its text as the snippet.
 */
export function pinnedMessageHits(
  messages: readonly UIMessage[],
  pinnedIds: readonly string[],
  query: string,
): MessageSearchHit[] {
  const pinned = new Set(pinnedIds);
  if (pinned.size === 0) return [];

  if (query.trim()) return messageSearchHits(messages, query, pinned);

  return messages.flatMap((message) => {
    if (!message.id || !pinned.has(message.id)) return [];
    if (message.role !== 'user' && message.role !== 'assistant') return [];

    const text = message.parts
      .flatMap((part) => (part.type === 'text' ? [part.text] : []))
      .join(' ')
      .replace(/\s+/g, ' ')
      .trim();
    const snippet = text.length > PREVIEW_LENGTH ? `${text.slice(0, PREVIEW_LENGTH)}…` : text;

    return [{ messageId: message.id, role: message.role, snippet }];
  });
}
