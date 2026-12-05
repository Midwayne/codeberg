import { hash } from '../../core/message-fingerprint.js';
import { titleTranscript } from '../../core/title.js';
import { load } from './reading.js';
import type { WebSessionRecord } from './records.js';
import type { WebSessionStoreState } from './state.js';
import { serial, write } from './writing.js';

/**
 * Applies a title the model wrote for run `runId` once its reply is saved.
 * Skipped once a newer run asks different questions, so an old title never
 * replaces a newer one, and for renamed or deleted chats. A regenerated answer
 * asks the same questions, so the title it would have reused still applies.
 * `updatedAt` stays so the sidebar keeps its order.
 */
export async function retitle(
  state: WebSessionStoreState,
  id: string,
  title: string,
  runId: string,
  questions: string,
): Promise<WebSessionRecord | null> {
  return serial(state, id, async () => {
    const record = await load(state, id);
    if (!record || record.titleEdited) return record;
    if (record.serverRunId !== runId && hash(titleTranscript(record.messages)) !== questions) return record;

    if (record.title === title && record.titledQuestions === questions) return record;

    // The questions are recorded only once their title is saved, so a failed title can be asked for again.
    const updated = { ...record, title, titledQuestions: questions };
    await write(state, updated);

    return updated;
  });
}
