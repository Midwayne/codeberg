import type { UIMessage } from 'ai';
import type { WebSessionStore } from '../sessions/store.js';
import { RunError, type RunInput } from './types.js';

const RELOAD = 'Chat history changed in another tab. Reload this chat before sending a follow-up.';

/**
 * A browser that knows the server owns a chat sends the ordered message ids and only
 * the messages the server may not have. Rebuild the full history from the saved chat,
 * so the usual history checks and the run see exactly what a full request would carry.
 */
export async function restoreHistory(sessions: WebSessionStore, input: RunInput): Promise<void> {
  const history = input.history;
  if (!history) return;

  delete input.history;
  const record = await sessions.load(input.chatId);
  if (!record?.serverRunId) throw new RunError(409, RELOAD);

  const sent = new Map(input.messages.map((message) => [message.id, message]));
  input.messages = history.map((id, index): UIMessage => {
    const saved = record.messages[index];
    const message = saved?.id === id ? saved : sent.get(id);
    if (!message) throw new RunError(409, RELOAD);

    return message;
  });
}
