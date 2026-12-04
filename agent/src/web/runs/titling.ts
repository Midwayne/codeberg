import type { UIMessage } from 'ai';

import { isShortQuestion } from '../../core/title.js';
import type { ResolvedModelSelection } from '../chat-routes.js';
import type { WebSessionStore } from '../sessions/store.js';
import type { SearchRun } from './types.js';

/** Names a chat from its conversation so far; undefined keeps the current title. */
export type ChatTitler = (
  messages: readonly UIMessage[],
  selection: ResolvedModelSelection,
  signal: AbortSignal,
) => Promise<string | undefined>;

/* The first turn names the chat; the third renames it once the topic has settled. */
const TITLE_TURNS = new Set([1, 3]);

/**
 * Starts naming the chat alongside the reply, so the title is usually ready
 * when the run is saved. Never rejects: a failed title keeps the current one.
 */
export function startRunTitle(
  run: SearchRun,
  messages: readonly UIMessage[],
  sessions: WebSessionStore,
  titler?: ChatTitler,
): Promise<string | undefined> {
  const selection = run.record.selection;
  if (!titler || !selection) return Promise.resolve(undefined);

  const turns = messages.filter((message) => message.role === 'user').length;
  if (!TITLE_TURNS.has(turns)) return Promise.resolve(undefined);

  // A short first question already reads as a title; the third turn still renames it.
  if (turns === 1 && isShortQuestion(messages)) return Promise.resolve(undefined);

  return titleUnlessRenamed(run, messages, selection, sessions, titler).catch((error: unknown) => {
    if (!run.controller.signal.aborted) console.error('chat title failed:', error);

    return undefined;
  });
}

async function titleUnlessRenamed(
  run: SearchRun,
  messages: readonly UIMessage[],
  selection: ResolvedModelSelection,
  sessions: WebSessionStore,
  titler: ChatTitler,
): Promise<string | undefined> {
  // A title the user chose is never replaced.
  const meta = await sessions.meta(run.record.chatId);
  if (meta?.titleEdited) return undefined;

  return titler(messages, selection, run.controller.signal);
}
