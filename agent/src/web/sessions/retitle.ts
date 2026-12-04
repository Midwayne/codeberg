import { load } from './reading.js';
import type { WebSessionRecord } from './records.js';
import type { WebSessionStoreState } from './state.js';
import { serial, write } from './writing.js';

/**
 * Applies a title the model wrote after the reply was saved. A renamed or
 * deleted chat is left alone, and `updatedAt` stays so the sidebar keeps its order.
 */
export async function retitle(
  state: WebSessionStoreState,
  id: string,
  title: string,
): Promise<WebSessionRecord | null> {
  return serial(state, id, async () => {
    const record = await load(state, id);
    if (!record || record.titleEdited || record.title === title) return record;

    const updated = { ...record, title };
    await write(state, updated);

    return updated;
  });
}
