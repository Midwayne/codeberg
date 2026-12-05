import { load } from './reading.js';
import type { WebSessionRecord } from './records.js';
import type { WebSessionStoreState } from './state.js';
import { serial, write } from './writing.js';

/**
 * Applies a title the model wrote for run `runId` once its reply is saved. Skipped once a
 * newer run has started, so an old title never replaces a newer one, and for
 * renamed or deleted chats. `updatedAt` stays so the sidebar keeps its order.
 */
export async function retitle(
  state: WebSessionStoreState,
  id: string,
  title: string,
  runId: string,
  turn: number,
): Promise<WebSessionRecord | null> {
  return serial(state, id, async () => {
    const record = await load(state, id);
    if (!record || record.titleEdited || record.serverRunId !== runId) return record;

    // The turn is recorded only once its title is saved, so a failed title can be asked for again.
    const updated = { ...record, title, titledTurn: Math.max(turn, record.titledTurn ?? 0) };
    await write(state, updated);

    return updated;
  });
}
