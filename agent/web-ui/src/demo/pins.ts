const PINS_PATH = /^\/api\/sessions\/([^/]+)\/pins$/;

/** Pinned message ids per demo chat, kept until the page reloads. */
const pinsByChat = new Map<string, string[]>();

/** Lists and toggles pinned messages in memory, as the server would. */
export function pinsDemoResponse(url: URL, init?: RequestInit): Response | undefined {
  const match = PINS_PATH.exec(url.pathname);
  if (!match) return undefined;

  const chatId = decodeURIComponent(match[1]!);
  const current = pinsByChat.get(chatId) ?? [];

  if (init?.method !== 'PATCH') return Response.json({ messageIds: current });

  const { messageId, pinned } = JSON.parse(String(init.body)) as { messageId: string; pinned: boolean };
  const others = current.filter((id) => id !== messageId);
  const messageIds = pinned ? [...others, messageId] : others;

  pinsByChat.set(chatId, messageIds);

  return Response.json({ messageIds });
}
