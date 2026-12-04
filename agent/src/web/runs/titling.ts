import type { UIMessage } from 'ai';

import { isShortQuestion, titleTranscript } from '../../core/title.js';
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

/* How long a finished reply waits for its title before it is saved without one. */
const TITLE_GRACE_MS = 1_500;

/** A title ready when the reply is saved, or one still on its way. */
export type SettledTitle = { title?: string; late?: Promise<string | undefined> };

/**
 * Starts naming the chat alongside the reply. Stopping the reply does not
 * cancel the title; only shutting down does. Never rejects.
 */
export function startRunTitle(
  run: SearchRun,
  messages: readonly UIMessage[],
  sessions: WebSessionStore,
  titler?: ChatTitler,
): Promise<string | undefined> {
  const selection = run.record.selection;
  if (!titler || !selection || !titleTurn(messages)) return Promise.resolve(undefined);

  const signal = shutdownSignal(run.controller.signal);

  return titleUnlessChosen(run.record.chatId, sessions, () => titler(messages, selection, signal))
    .catch((error: unknown) => {
      if (!signal.aborted) console.error('chat title failed:', error);

      return undefined;
    });
}

/** Waits briefly for a pending title so a finished reply is never held back for long. */
export async function settleTitle(pending: Promise<string | undefined>): Promise<SettledTitle> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const grace = new Promise<'late'>((resolve) => {
    timer = setTimeout(() => resolve('late'), TITLE_GRACE_MS);
  });

  const first = await Promise.race([pending.then((title) => ({ title })), grace]);
  clearTimeout(timer);

  return first === 'late' ? { late: pending } : first;
}

/** Saves a title that arrived after its reply; call once the reply is saved. */
export function applyLateTitle(sessions: WebSessionStore, chatId: string, settled: SettledTitle): void {
  void settled.late
    ?.then((title) => (title ? sessions.retitle(chatId, title) : undefined))
    .catch((error: unknown) => console.error('chat title save failed:', error));
}

function titleTurn(messages: readonly UIMessage[]): boolean {
  const turns = messages.filter((message) => message.role === 'user').length;
  if (!TITLE_TURNS.has(turns)) return false;

  // Attachments alone leave nothing to name the chat from.
  if (!titleTranscript(messages)) return false;

  // A short first question already reads as a title; the third turn still renames it.
  return turns !== 1 || !isShortQuestion(messages);
}

function shutdownSignal(runSignal: AbortSignal): AbortSignal {
  const controller = new AbortController();
  const abort = () => {
    if (runSignal.reason === 'shutdown') controller.abort('shutdown');
  };

  if (runSignal.aborted) abort();
  else runSignal.addEventListener('abort', abort, { once: true });

  return controller.signal;
}

async function titleUnlessChosen(
  chatId: string,
  sessions: WebSessionStore,
  name: () => Promise<string | undefined>,
): Promise<string | undefined> {
  const meta = await sessions.meta(chatId);

  // A title the user chose is never replaced, and a branch keeps the label that names its source.
  if (meta?.titleEdited || meta?.parentId) return undefined;

  return name();
}
