import { load } from './reading.js';
import type { WebSessionRecord } from './records.js';
import type { WebSessionStoreState } from './state.js';
import { serial, write } from './writing.js';

const MAX_MESSAGE_ID_LENGTH = 200;

/** A message id as the browser stores it: a non-empty string of bounded length. */
export function isValidMessageId(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= MAX_MESSAGE_ID_LENGTH;
}

/**
 * Pins or unpins one message, leaving `updatedAt` alone so the sidebar keeps its order.
 * A reply can be pinned as soon as it finishes, before its save lands: the next save keeps
 * the pin once the message is in the chat and drops it otherwise (see `keptPins`).
 * Null when the chat is missing.
 */
export async function setMessagePin(
  state: WebSessionStoreState,
  id: string,
  messageId: string,
  pinned: boolean,
): Promise<string[] | null> {
  return serial(state, id, async () => {
    const record = await load(state, id);
    if (!record) return null;

    const updated = withPin(record, messageId, pinned);
    await write(state, updated);

    return updated.pinnedMessageIds ?? [];
  });
}

function withPin(record: WebSessionRecord, messageId: string, pinned: boolean): WebSessionRecord {
  const others = (record.pinnedMessageIds ?? []).filter((id) => id !== messageId);
  const pins = pinned ? [...others, messageId] : others;

  const { pinnedMessageIds: _previous, ...rest } = record;

  return pins.length > 0 ? { ...rest, pinnedMessageIds: pins } : rest;
}
