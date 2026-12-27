import { writeJsonAtomic } from '../../core/fs.js';
import { prune, spill } from './blobs.js';
import { chatPath, writeMeta } from './meta.js';
import { load, loadStored } from './reading.js';
import { keptPins, type WebSessionRecord } from './records.js';
import type { ModelSelection } from '../../core/model-types.js';
import type { WebSessionStoreState } from './state.js';

export async function save(state: WebSessionStoreState, record: WebSessionRecord): Promise<void> {
  await serial(state, record.id, () => write(state, record));
}

export type UpsertInput = Pick<WebSessionRecord, 'id' | 'messages'> & {
  title?: string;
  parentId?: string;
  serverRunId?: string;
  /** A server run just finished with this reply, so the chat becomes unread. */
  responded?: boolean;
  /** The chat's own model; `null` follows the default again, absent keeps the saved one. */
  model?: ModelSelection | null;
};

export async function upsert(
  state: WebSessionStoreState,
  { responded, model, ...input }: UpsertInput,
): Promise<WebSessionRecord> {
  return serial(state, input.id, async () => {
    const existing = state.native ? await state.native.beforeUpsert(input.id, input.serverRunId) : await load(state, input.id);
    // A server run owns the messages; a model the browser has not stored yet still applies.
    if (existing?.serverRunId && !input.serverRunId) return keepModel(state, existing, model);

    const now = Date.now();
    const record: WebSessionRecord = {
      ...input,
      ...readState(existing, responded ? now : undefined),
      ...chatModel(existing, model),
      ...keptPins(existing, input.messages),
      // Without a title, keep the saved one; a new chat starts untitled.
      title: input.title ?? existing?.title ?? 'New chat',
      createdAt: existing?.createdAt ?? now,
      updatedAt: now,
      ...(input.parentId || existing?.parentId
        ? { parentId: input.parentId ?? existing?.parentId }
        : {}),
      pinned: existing?.pinned === true,
      archived: existing?.archived === true,
      // Browser saves resend the derived title; a rename outranks it.
      ...(existing?.titleEdited ? { title: existing.title, titleEdited: true } : {}),
      ...(existing?.titledQuestions ? { titledQuestions: existing.titledQuestions } : {}),
    };

    await write(state, record);

    return record;
  });
}

export type SessionPatch = {
  title?: string;
  read?: true;
  model?: ModelSelection | null;
  flags: { pinned?: boolean; archived?: boolean };
};

function applyPatch(record: WebSessionRecord, patch: Partial<SessionPatch>): WebSessionRecord {
  const updated = { ...record, ...patch.flags };

  if (patch.title !== undefined) {
    updated.title = patch.title;
    updated.titleEdited = true;
  }

  if (patch.read) updated.readAt = Math.max(Date.now(), record.respondedAt ?? 0);
  if (patch.model === null) delete updated.model;
  else if (patch.model !== undefined) updated.model = patch.model;

  return updated;
}

/** Keep full records for callers that need the updated transcript. */
export function edit(state: WebSessionStoreState, id: string, patch: Partial<SessionPatch>) {
  return serial(state, id, async () => {
    const record = await load(state, id);
    if (!record) return null;

    const updated = applyPatch(record, patch);
    await write(state, updated);

    return updated;
  });
}

export async function patchMetadata(state: WebSessionStoreState, id: string, patch: SessionPatch) {
  return (await editMetadata(state, id, (record) => applyPatch(record, patch))) !== null;
}

/** Only change metadata. JSON messages retain their stored references, so no blobs need pruning. */
export function editMetadata(
  state: WebSessionStoreState,
  id: string,
  update: (record: WebSessionRecord) => WebSessionRecord,
) {
  return serial(state, id, async () => {
    const record = await loadStored(state, id);
    if (!record || record.id !== id) return null;

    const updated = update(record);

    if (state.native) {
      await state.native.save(updated);
    } else {
      await writeJsonAtomic(chatPath(state.dir, id), updated);
      await writeMeta(state, updated);
    }

    return updated;
  });
}

async function keepModel(
  state: WebSessionStoreState,
  existing: WebSessionRecord,
  model?: ModelSelection | null,
): Promise<WebSessionRecord> {
  if (model === undefined) return existing;

  const updated = applyPatch(existing, { model });

  await write(state, updated);

  return updated;
}

function chatModel(existing: WebSessionRecord | null, model?: ModelSelection | null): Pick<WebSessionRecord, 'model'> {
  if (model === null) return {};

  const chosen = model ?? existing?.model;

  return chosen ? { model: chosen } : {};
}

/** Read and reply times carry over every message save; a finished run sets a new reply time. */
function readState(existing: WebSessionRecord | null, respondedAt?: number): Pick<WebSessionRecord, 'respondedAt' | 'readAt'> {
  const replied = respondedAt ?? existing?.respondedAt;

  return {
    ...(replied === undefined ? {} : { respondedAt: replied }),
    ...(existing?.readAt === undefined ? {} : { readAt: existing.readAt }),
  };
}

/**
 * Blobs land before the chat file that references them, so a crash never leaves
 * a dangling reference; blobs the new file no longer uses are pruned afterwards.
 */
export async function write(state: WebSessionStoreState, record: WebSessionRecord): Promise<void> {
  if (state.native) return state.native.save(record);

  const { value: messages, refs } = await spill(state.dir, record.id, record.messages);
  await writeJsonAtomic(chatPath(state.dir, record.id), { ...record, messages });
  await writeMeta(state, record);
  await prune(state.dir, record.id, refs);
}

export async function serial<T>(
  state: WebSessionStoreState,
  id: string,
  operation: () => Promise<T>,
): Promise<T> {
  const prior = state.writes.get(id) ?? Promise.resolve();
  const result = prior.catch(() => undefined).then(() => state.native ? state.native.editing(id, operation) : operation());
  const settled = result.then(
    () => undefined,
    () => undefined,
  );

  state.writes.set(id, settled);
  try {
    return await result;
  } finally {
    if (state.writes.get(id) === settled) state.writes.delete(id);
  }
}
