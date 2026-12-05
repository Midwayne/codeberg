import type { UIMessage } from 'ai';

import { hash } from '../../core/message-fingerprint.js';
import { isShortQuestion, shortQuestionTitle, titleTranscript, userQuestions } from '../../core/title.js';
import { isTimeout } from '../themes/service.js';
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

/** A title on its way, for the questions fingerprinted as `questions`. */
export type PendingTitle = { questions: string; title: Promise<string | undefined>; cancel: () => void };

type SharedTitle = { title: Promise<string | undefined>; controller: AbortController; holders: number };

/**
 * Title requests outlive their replies, so the run manager owns them: closing
 * aborts every request and waits for any title still being saved.
 */
export class RunTitles {
  private readonly controller = new AbortController();
  private readonly pending = new Set<Promise<unknown>>();
  private readonly shared = new Map<string, SharedTitle>();

  track<T>(work: Promise<T>): Promise<T> {
    const settled = work.finally(() => this.pending.delete(settled));
    this.pending.add(settled);

    return settled;
  }

  /**
   * Joins the title already being made under `key`, or starts one with `make`.
   * A regenerated answer thus reuses its first request instead of paying again.
   * The request is aborted only once every run holding it has cancelled.
   */
  share(key: string, make: (signal: AbortSignal) => Promise<string | undefined>): Omit<PendingTitle, 'questions'> {
    const entry = this.shared.get(key) ?? this.start(key, make);
    entry.holders += 1;

    let released = false;
    const cancel = () => {
      if (released) return;

      released = true;
      entry.holders -= 1;
      if (entry.holders > 0) return;

      if (this.shared.get(key) === entry) this.shared.delete(key);
      entry.controller.abort('cancelled');
    };

    return { title: entry.title, cancel };
  }

  private start(key: string, make: (signal: AbortSignal) => Promise<string | undefined>): SharedTitle {
    const controller = new AbortController();
    const title = this.track(make(AbortSignal.any([this.controller.signal, controller.signal])));

    const entry: SharedTitle = { title, controller, holders: 0 };
    this.shared.set(key, entry);

    void title.then(() => {
      if (this.shared.get(key) === entry) this.shared.delete(key);
    });

    return entry;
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
 * Starts naming the chat alongside the reply. A short first question names it
 * without a model call. Never rejects; `cancel` or closing `titles` stops it.
 */
export function startRunTitle(
  run: SearchRun,
  messages: readonly UIMessage[],
  sessions: WebSessionStore,
  titles: RunTitles,
  titler?: ChatTitler,
): PendingTitle | undefined {
  const selection = run.record.selection;
  if (!titler || !selection || !titleTurn(messages)) return undefined;

  const chatId = run.record.chatId;
  const questions = hash(titleTranscript(messages));

  const naming = async (signal: AbortSignal) => {
    if (!await wantsTitle(sessions, chatId, questions)) return undefined;

    if (isShortQuestion(messages) && userQuestions(messages).length === 1) return shortQuestionTitle(messages);

    return titler(messages, selection, signal);
  };

  const shared = titles.share(`${chatId}\n${questions}`, (signal) => naming(signal).catch((error: unknown) => {
    reportTitleFailure(error, signal);

    return undefined;
  }));

  return { questions, ...shared };
}

/**
 * Saves the title once it arrives; call after the reply is saved. A failed or
 * interrupted reply cancels its title, so the turn is named when it is retried.
 */
export function applyRunTitle(sessions: WebSessionStore, run: SearchRun, pending: PendingTitle | undefined, titles: RunTitles): void {
  if (!pending) return;

  if (run.record.status !== 'completed' && run.record.status !== 'stopped') {
    pending.cancel();

    return;
  }

  const saving = pending.title.then((title) => title
    ? sessions.retitle(run.record.chatId, title, run.record.id, pending.questions)
    : undefined);

  void titles.track(saving).catch((error: unknown) => console.error('chat title save failed:', error));
}

/** A renamed chat, a branch, or questions already titled keep their title. */
async function wantsTitle(sessions: WebSessionStore, chatId: string, questions: string): Promise<boolean> {
  const meta = await sessions.meta(chatId);

  return !meta?.titleEdited && !meta?.parentId && meta?.titledQuestions !== questions;
}

/**
 * True on the first and third questions, unless the chat opened with only an
 * attachment. Scheduled follow-ups are not questions, so they never count.
 */
function titleTurn(messages: readonly UIMessage[]): boolean {
  const questions = userQuestions(messages);
  if (!TITLE_TURNS.has(questions.length)) return false;

  return titleTranscript(questions.slice(0, 1)) !== '';
}

/** A timed-out or cancelled title is expected and only noted; anything else is an error. */
function reportTitleFailure(error: unknown, signal: AbortSignal): void {
  if (signal.aborted) return;

  if (isTimeout(error)) {
    console.warn('chat title skipped: the model took too long');

    return;
  }

  console.error('chat title failed:', error);
}
