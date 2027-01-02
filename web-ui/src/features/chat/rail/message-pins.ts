import type { UIMessage } from 'ai';

import { jsonInit, readJson } from '@/shared/api/http';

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

/** Markdown syntax to drop from a preview, applied in order. Line rules run before inline ones. */
const MARKDOWN_TO_PLAIN: ReadonlyArray<[RegExp, string | ((match: string, ...groups: string[]) => string)]> = [
  // Fence lines, with their language tag.
  [/^\s*(?:```|~~~).*$/gm, ''],
  // Table rules such as |---|:--:|.
  [/^[ \t|:]*-[ \t|:-]*$/gm, ''],
  // Table rows: cell borders become spaces.
  [/^\s*\|(.*)\|\s*$/gm, (_row, cells: string) => cells.replace(/\|/g, ' ')],
  // Headings, quotes, bullets, and numbered steps.
  [/^\s{0,3}(?:#{1,6}|>|[-*+]|\d+[.)])\s+/gm, ''],
  // Citations such as [path:12-40], which render as chips in the answer.
  [/\s*\[[^\]\s]+:\d+(?:-\d+)?\]/g, ''],
  // Links keep their label.
  [/\[([^\]]*)\]\([^)]*\)/g, '$1'],
  [/\*\*|~~|`/g, ''],
];

/** One line of plain text for a pinned message's entry in the list. */
export function pinPreview(message: UIMessage): string {
  const markdown = message.parts
    .flatMap((part) => (part.type === 'text' ? [part.text] : []))
    .join('\n');

  const plain = MARKDOWN_TO_PLAIN.reduce(
    (text, [pattern, replacement]) => text.replace(pattern, replacement as string),
    markdown,
  );

  const text = plain.replace(/\s+/g, ' ').trim();

  return text || (message.role === 'user' ? 'Your message' : 'Reply without text');
}
