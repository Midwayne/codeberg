import type { IncomingMessage, ServerResponse } from 'node:http';

import { readJson, sendJson, sendText } from '../http.js';
import { readContextStats } from './context-stats.js';
import { isValidMessageId } from './message-pins.js';
import { WebSessionStore, isValidSessionId } from './store.js';

const CONTEXT_SUFFIX = '/context';
const PINS_SUFFIX = '/pins';

/**
 * Routes one chat's sub-resources (`<id>/context`, `<id>/pins`).
 * Returns false when `rest` names no sub-resource, so the caller handles it.
 */
export async function routeChatResource(
  req: IncomingMessage,
  res: ServerResponse,
  store: WebSessionStore,
  rest: string,
): Promise<boolean> {
  if (rest.endsWith(CONTEXT_SUFFIX)) {
    await routeContextStats(req, res, store, rest.slice(0, -CONTEXT_SUFFIX.length));
    return true;
  }

  if (rest.endsWith(PINS_SUFFIX)) {
    await routeMessagePins(req, res, store, rest.slice(0, -PINS_SUFFIX.length));
    return true;
  }

  return false;
}

/** Context usage for one chat, recorded as its turns run. */
async function routeContextStats(req: IncomingMessage, res: ServerResponse, store: WebSessionStore, id: string): Promise<void> {
  if (req.method !== 'GET') return sendText(res, 405, 'method not allowed');

  if (!isValidSessionId(id)) return sendText(res, 400, 'invalid session id');

  return sendJson(res, 200, await readContextStats(store.dir, id));
}

/** The chat's pinned messages: GET lists them; PATCH `{ messageId, pinned }` changes one. */
async function routeMessagePins(req: IncomingMessage, res: ServerResponse, store: WebSessionStore, id: string): Promise<void> {
  if (!isValidSessionId(id)) return sendText(res, 400, 'invalid session id');

  if (req.method === 'GET') {
    // A chat that is not saved yet has no pins.
    const meta = await store.meta(id);

    return sendJson(res, 200, { messageIds: meta?.pinnedMessageIds ?? [] });
  }

  if (req.method !== 'PATCH') return sendText(res, 405, 'method not allowed');

  const body = await readJson(req);
  if (!isValidMessageId(body?.messageId) || typeof body?.pinned !== 'boolean') {
    return sendText(res, 400, 'expected a messageId and a pinned boolean');
  }

  const messageIds = await store.setMessagePin(id, body.messageId, body.pinned);

  return messageIds ? sendJson(res, 200, { messageIds }) : sendText(res, 404, 'message not found');
}
