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

/** A title request for the chat's `turn`th question. */
export type PendingTitle = { turn: number; title: Promise<string | undefined> };

/**
 * Title requests outlive their replies, so the run manager owns them: closing
 * aborts every request and waits for any title still being saved.
 */
export class RunTitles {
  private readonly controller = new AbortController();
  private readonly pending = new Set<Promise<unknown>>();

  get signal(): AbortSignal {
    return this.controller.signal;
  }

  track<T>(work: Promise<T>): Promise<T> {
    const settled = work.finally(() => this.pending.delete(settled));
    this.pending.add(settled);

    return settled;
  }

  /** Resolves once every title has been saved or dropped, including titles started meanwhile. */
  async settled(): Promise<void> {
    while (this.pending.size) await Promise.allSettled([...this.pending]);
  }

  async close(): Promise<void> {
    this.controller.abort('shutdown');

    await this.settled();
  }
}

/**
 * Starts naming the chat alongside the reply. Stopping the reply does not
 * cancel the title; only closing `titles` does. Never rejects.
 */
export function startRunTitle(
  run: SearchRun,
  messages: readonly UIMessage[],
  sessions: WebSessionStore,
  titles: RunTitles,
  titler?: ChatTitler,
): PendingTitle | undefined {
  const selection = run.record.selection;
  const turn = titleTurn(messages);
  if (!titler || !selection || !turn) return undefined;

  const naming = async () => {
    if (!await wantsTitle(sessions, run.record.chatId, turn)) return undefined;

    return titler(messages, selection, titles.signal);
  };

  const title = titles.track(naming().catch((error: unknown) => {
    if (!titles.signal.aborted) console.error('chat title failed:', error);

    return undefined;
  }));

  return { turn, title };
}

/** Saves the title once it arrives; call after the reply is saved. */
export function applyRunTitle(sessions: WebSessionStore, run: SearchRun, pending: PendingTitle | undefined, titles: RunTitles): void {
  if (!pending) return;

  const saving = pending.title.then((title) => title
    ? sessions.retitle(run.record.chatId, title, run.record.id, pending.turn)
    : undefined);

  void titles.track(saving).catch((error: unknown) => console.error('chat title save failed:', error));
}

/** A renamed chat, a branch, or a turn already titled keeps its title. */
async function wantsTitle(sessions: WebSessionStore, chatId: string, turn: number): Promise<boolean> {
  const meta = await sessions.meta(chatId);

  return !meta?.titleEdited && !meta?.parentId && (meta?.titledTurn ?? 0) < turn;
}

/** The question count to title now, or 0 when this turn is not titled. */
function titleTurn(messages: readonly UIMessage[]): number {
  const questions = messages.filter((message) => message.role === 'user');
  if (!TITLE_TURNS.has(questions.length)) return 0;

  // A chat opened with only an attachment keeps its title.
  if (!titleTranscript(questions.slice(0, 1))) return 0;

  // A short first question already reads as a title; the third turn still renames it.
  return questions.length === 1 && isShortQuestion(messages) ? 0 : questions.length;
}
