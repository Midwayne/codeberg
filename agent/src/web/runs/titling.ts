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

/* How long a completed reply waits for its title before it is saved without one. */
const TITLE_GRACE_MS = 1_500;

/** A title ready when the reply is saved, or one still on its way. */
export type SettledTitle = { title?: string; late?: Promise<string | undefined> };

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

  async close(): Promise<void> {
    this.controller.abort('shutdown');

    await Promise.allSettled([...this.pending]);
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
): Promise<string | undefined> {
  const selection = run.record.selection;
  const turn = titleTurn(messages);
  if (!titler || !selection || !turn) return Promise.resolve(undefined);

  const naming = async () => {
    if (!await sessions.claimTitleTurn(run.record.chatId, turn)) return undefined;

    return titler(messages, selection, titles.signal);
  };

  return titles.track(naming().catch((error: unknown) => {
    if (!titles.signal.aborted) console.error('chat title failed:', error);

    return undefined;
  }));
}

/**
 * A completed reply waits briefly so its title usually lands in the same save;
 * a stopped or failed one is saved at once.
 */
export async function settleTitle(pending: Promise<string | undefined>, wait: boolean): Promise<SettledTitle> {
  if (!wait) return { late: pending };

  let timer: ReturnType<typeof setTimeout> | undefined;
  const grace = new Promise<'late'>((resolve) => {
    timer = setTimeout(() => resolve('late'), TITLE_GRACE_MS);
  });

  const first = await Promise.race([pending.then((title) => ({ title })), grace]);
  clearTimeout(timer);

  return first === 'late' ? { late: pending } : first;
}

/** Saves a title that arrived after its reply; call once the reply is saved. */
export function applyLateTitle(sessions: WebSessionStore, run: SearchRun, settled: SettledTitle, titles: RunTitles): void {
  if (!settled.late) return;

  const saving = settled.late.then((title) => (title ? sessions.retitle(run.record.chatId, title, run.record.id) : undefined));

  void titles.track(saving).catch((error: unknown) => console.error('chat title save failed:', error));
}

/** The question count to title now, or 0 when this turn is not titled. */
function titleTurn(messages: readonly UIMessage[]): number {
  const turns = messages.filter((message) => message.role === 'user').length;
  if (!TITLE_TURNS.has(turns)) return 0;

  // Attachments alone leave nothing to name the chat from.
  if (!titleTranscript(messages)) return 0;

  // A short first question already reads as a title; the third turn still renames it.
  return turns === 1 && isShortQuestion(messages) ? 0 : turns;
}
