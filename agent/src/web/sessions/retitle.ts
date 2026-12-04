import { load } from './reading.js';
import type { WebSessionRecord } from './records.js';
import type { WebSessionStoreState } from './state.js';
import { serial, write } from './writing.js';

/**
 * Applies a title the model wrote after run `runId` was saved. Skipped once a
 * newer run has started, so an old title never replaces a newer one, and for
 * renamed or deleted chats. `updatedAt` stays so the sidebar keeps its order.
 */
export async function retitle(
  state: WebSessionStoreState,
  id: string,
  title: string,
  runId: string,
): Promise<WebSessionRecord | null> {
  return serial(state, id, async () => {
    const record = await load(state, id);
    if (!record || record.titleEdited || record.serverRunId !== runId || record.title === title) return record;

    const updated = { ...record, title };
    await write(state, updated);

    return updated;
  });
}

/**
 * Claims the model title for the chat's `turn`th question. False for renamed
 * chats, branches, and a turn already titled, so regenerating an answer does
 * not pay for another title.
 */
export async function claimTitleTurn(state: WebSessionStoreState, id: string, turn: number): Promise<boolean> {
  return serial(state, id, async () => {
    const record = await load(state, id);
    if (!record || record.titleEdited || record.parentId || (record.titledTurn ?? 0) >= turn) return false;

    await write(state, { ...record, titledTurn: turn });

    return true;
  });
}
