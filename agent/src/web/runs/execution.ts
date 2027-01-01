import { chatScope } from '../../core/chat-scope.js';
import { join } from 'node:path';
import { toolJournal, type ToolJournalContext } from '../../core/runs/tools.js';
import type { LearningService } from '../../core/learning/service.js';
import type { WebSessionStore } from '../sessions/store.js';
import { settleInterruptedEvents } from './terminal.js';
import { saveRunSession } from './persistence.js';
import { notify, publish } from './stream.js';
import type { ChatGenerator, SearchRun } from './types.js';
import { applyRunTitle, startRunTitle, type ChatTitler, type PendingTitle, type RunTitles } from './titling.js';

export interface RunServices {
  learning?: LearningService;
  /** Names the chat on its first and third turns; absent keeps the first prompt as title. */
  titler?: ChatTitler;
  /** Owner of title requests that outlive their run; the run manager closes it. Absent, no title is asked for. */
  titles?: RunTitles;
}

export async function executeRun(run: SearchRun, generate: ChatGenerator, sessions: WebSessionStore, services: RunServices = {}) {
  const titles = services.titles;
  const context: ToolJournalContext = { pending: new Set(), append: async (entry) => {
    try {
      await run.journal.append(entry);
      run.tools.push(entry);
    } catch (error) {
      run.controller.abort(error);
      throw error;
    }
  } };
  await chatScope.run(join(sessions.dir, run.record.chatId), () => toolJournal.run(context, async () => {
    let generation: Awaited<ReturnType<ChatGenerator>> | undefined;
    let title: PendingTitle | undefined;
    try {
      run.controller.signal.throwIfAborted();
      const messages = await run.journal.history(run.record);
      run.controller.signal.throwIfAborted();

      // A title is paid for, so it is asked for only once the model has started answering.
      const startTitle = () => {
        title ??= startRunTitle(run, messages, sessions, titles, services.titler);
      };

      generation = await generate({ messages, selection: run.record.selection,
        signal: run.controller.signal, runId: run.record.id });
      await consumeRun(run, generation.stream, startTitle);
      if (run.record.status === 'running') run.record.status = 'completed';
    } catch (error) {
      if (!run.controller.signal.aborted) run.controller.abort(error);

      run.record.status = run.controller.signal.aborted
        ? run.controller.signal.reason === 'shutdown' ? 'interrupted' : run.controller.signal.reason === 'stop' ? 'stopped' : 'failed'
        : 'failed';
      run.record.error = String(error);
    } finally {
      try {
        await Promise.allSettled([...context.pending]);
        await saveRunWithTitle(run, sessions, services.learning, title, titles);
      } finally {
        await generation?.close?.();
        notify(run);
      }
    }
  }));
}

/**
 * Saves the finished run, then applies its title in a save of its own, without
 * waiting for it. A run that could not be saved gets no title, so its request stops.
 */
async function saveRunWithTitle(run: SearchRun, sessions: WebSessionStore, learning: LearningService | undefined,
  title: PendingTitle | undefined, titles: RunTitles | undefined): Promise<void> {
  try {
    if (run.record.status !== 'completed') await finishInterruptedRun(run);

    run.record.finishedAt = Date.now();
    await run.journal.save(run.record);
    await run.journal.close();
    await saveRunSession(sessions, run, learning);
  } catch (error) {
    title?.cancel();
    throw error;
  }

  applyRunTitle(sessions, run, title, titles);
}

/** Chunks read ahead of the journal; beyond this the reader waits for the disk. */
const MAX_UNSYNCED_CHUNKS = 256;

/** Chunks the stream sends around the model's output rather than as part of it. */
const CONTROL_CHUNKS = new Set(['start', 'start-step', 'finish-step', 'finish', 'error', 'abort', 'message-metadata']);

async function consumeRun(run: SearchRun, stream: ReadableStream<import('ai').UIMessageChunk>, onOutput: () => void) {
  const reader = stream.getReader();
  const abort = () => void reader.cancel().catch(() => undefined);
  run.controller.signal.addEventListener('abort', abort, { once: true });
  // Reading continues while earlier chunks sync; each is still published only once durable.
  const publishing = new PublishQueue(run);
  try {
    while (true) {
      run.controller.signal.throwIfAborted();
      publishing.throwIfFailed();
      const next = await reader.read();
      run.controller.signal.throwIfAborted();
      if (next.done) {
        await publishing.drain();
        if (!run.events.some((event) => ['finish', 'error', 'abort'].includes(event.type))) throw new Error('Provider stream ended before completion.');

        break;
      }

      if (next.value.type === 'error') {
        run.record.status = 'failed';
        run.record.error = next.value.errorText;
      }
      if (next.value.type === 'abort') run.record.status = 'stopped';
      if (!CONTROL_CHUNKS.has(next.value.type)) onOutput();

      await publishing.add(next.value);
    }
  } catch (error) {
    await publishing.settle();
    // Stop both provider generation and its stream before releasing run ownership.
    if (!run.controller.signal.aborted) run.controller.abort(error);

    await reader.cancel(error).catch(() => undefined);
    throw error;
  } finally {
    run.controller.signal.removeEventListener('abort', abort);
    reader.releaseLock();
  }
}

async function finishInterruptedRun(run: SearchRun): Promise<void> {
  try {
    await settleInterruptedEvents(run);
    await publish(run, run.record.status === 'stopped'
      ? { type: 'abort', reason: 'Stopped by user' }
      : { type: 'error', errorText: `Search interrupted: ${run.record.error ?? run.record.status}` });
  } catch {
    // The prior durable starts remain uncertain if storage itself failed.
  }
}

/** Publishes chunks in order without waiting for each one's sync before reading the next. */
class PublishQueue {
  private readonly inflight: Promise<void>[] = [];
  private failure: { error: unknown } | undefined;

  constructor(private readonly run: SearchRun) {}

  async add(chunk: import('ai').UIMessageChunk): Promise<void> {
    const published = publish(this.run, chunk).catch((error: unknown) => {
      this.failure ??= { error };
      // Stop the provider now; a reader waiting on a live stream would not notice otherwise.
      if (!this.run.controller.signal.aborted) this.run.controller.abort(error);
    });
    this.inflight.push(published);

    if (this.inflight.length >= MAX_UNSYNCED_CHUNKS) await this.inflight.shift();
  }

  throwIfFailed(): void {
    if (this.failure) throw this.failure.error;
  }

  /** Waits for every chunk, then reports the first failure. */
  async drain(): Promise<void> {
    await this.settle();
    this.throwIfFailed();
  }

  async settle(): Promise<void> {
    await Promise.all(this.inflight.splice(0));
  }
}
