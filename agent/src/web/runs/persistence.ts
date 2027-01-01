import { isDeepStrictEqual } from 'node:util';
import { readUIMessageStream, type UIMessage, type UIMessageChunk } from 'ai';
import { titleFromMessages } from '../../core/title.js';
import type { LearningService } from '../../core/learning/service.js';
import type { WebSessionMeta, WebSessionStore } from '../sessions/store.js';
import type { SearchRun } from './types.js';

export async function saveRunSession(
  sessions: WebSessionStore,
  run: SearchRun,
  learning?: LearningService,
  recovering?: WebSessionMeta,
) {
  const messages = await runMessages(run);
  const existing = await sessions.load(run.record.chatId);
  // An older recovered run cannot overwrite a newer turn or resurrect a deleted chat.
  if (!existing || existing.serverRunId !== run.record.id) return;
  if (sameMessages(existing.messages, messages)) {
    if (recovering && recovering.id === existing.id && recovering.serverRunId === run.record.id) {
      await sessions.rememberSavedRun(recovering);
    }

    return;
  }

  const record = await sessions.upsert({
    id: run.record.chatId,
    // A chat created without a title is named by its first question until the model names it.
    title: existing.title === 'New chat' ? titleFromMessages(messages) : existing.title,
    messages,
    serverRunId: run.record.id,
    responded: true,
  });
  await learning?.recordSession(record.id, record.messages, record.parentId).catch((error) => {
    console.error('learning session recording failed:', error);
  });
}

async function runMessages(run: SearchRun): Promise<UIMessage[]> {
  const messages = [...await run.journal.history(run.record)];
  let assistant: UIMessage | undefined;
  const stream = new ReadableStream({ start(controller) {
    for (const chunk of persistenceChunks(run.events)) controller.enqueue(chunk);

    controller.close();
  } });
  for await (const message of readUIMessageStream({ stream, onError: () => undefined })) {
    if (message.id) assistant = message;
  }
  if (assistant) messages.push(assistant);

  return messages;
}

/** Strip undefined keys and ignore object key order when comparing stored and reconstructed messages. */
function sameMessages(a: UIMessage[], b: UIMessage[]): boolean {
  return a.length === b.length
    && a.every((message, index) => isDeepStrictEqual(jsonValue(message), jsonValue(b[index])));
}

function jsonValue(value: unknown): unknown {
  return JSON.parse(JSON.stringify(value));
}

/**
 * Only the last SDK snapshot is saved. Fold adjacent plain deltas here so
 * reconnects and journal cursors still see every original event.
 */
export function* persistenceChunks(events: readonly UIMessageChunk[]): Generator<UIMessageChunk> {
  for (let index = 0; index < events.length; index++) {
    const chunk = events[index];
    if ((chunk.type !== 'text-delta' && chunk.type !== 'reasoning-delta') || chunk.providerMetadata) {
      yield chunk;
      continue;
    }

    let delta = chunk.delta;
    while (index + 1 < events.length) {
      const next = events[index + 1];
      if (next.type !== chunk.type || next.id !== chunk.id || next.providerMetadata) break;

      delta += next.delta;
      index++;
    }

    yield { ...chunk, delta };
  }
}
