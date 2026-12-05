import type { UIMessage } from 'ai';

import { hash } from '../../core/message-fingerprint.js';
import { isShortQuestion, titleFromMessages, titleTranscript } from '../../core/title.js';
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

  const questions = hash(titleTranscript(messages));
  const controller = new AbortController();
  const signal = AbortSignal.any([titles.signal, controller.signal]);

  const naming = async () => {
    if (!await wantsTitle(sessions, run.record.chatId, questions)) return undefined;

    if (isShortQuestion(messages) && messages.filter((message) => message.role === 'user').length === 1) {
      return titleFromMessages(messages);
    }

    return titler(messages, selection, signal);
  };

  const title = titles.track(naming().catch((error: unknown) => {
    reportTitleFailure(error, signal);

    return undefined;
  }));

  return { questions, title, cancel: () => controller.abort('cancelled') };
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

/** True on the first and third questions, unless the chat opened with only an attachment. */
function titleTurn(messages: readonly UIMessage[]): boolean {
  const questions = messages.filter((message) => message.role === 'user');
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
