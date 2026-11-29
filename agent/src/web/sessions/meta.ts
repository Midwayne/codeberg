import { readFile, stat } from 'node:fs/promises';
import { join } from 'node:path';
import { writeJsonAtomic } from '../../core/fs.js';
import { countTurns, isUnread, type WebSessionRecord, type WebSessionSummary } from './records.js';
import type { WebSessionStoreState } from './state.js';

/** Everything about a chat except its messages: what lists, schedules and run lookups need. */
export type WebSessionMeta = Omit<WebSessionRecord, 'messages'> & { turns: number };

type SavedMeta = { version: string; meta: WebSessionMeta };

export function metaPath(dir: string, id: string): string {
  return join(dir, '.meta', `${id}.json`);
}

export function chatPath(dir: string, id: string): string {
  return join(dir, `${id}.json`);
}

/** The chat file's identity; a sidecar or cache entry is valid only while it matches. */
export async function chatVersion(dir: string, id: string): Promise<string | undefined> {
  const info = await stat(chatPath(dir, id), { bigint: true }).catch(() => undefined);

  return info?.isFile() ? `${info.ino}:${info.size}:${info.mtimeNs}` : undefined;
}

export function metaOf(record: WebSessionRecord): WebSessionMeta {
  const { messages, ...rest } = record;

  return { ...rest, turns: countTurns(messages) };
}

export function summaryOf(meta: WebSessionMeta): WebSessionSummary {
  return {
    id: meta.id,
    title: meta.title,
    updatedAt: meta.updatedAt,
    turns: meta.turns,
    pinned: meta.pinned === true,
    archived: meta.archived === true,
    ...(meta.parentId ? { parentId: meta.parentId } : {}),
    ...(isUnread(meta) ? { unread: true as const } : {}),
  };
}

/** Records metadata for the chat file just written. Best effort: a stale or missing sidecar only costs a full read. */
export async function writeMeta(state: WebSessionStoreState, record: WebSessionRecord): Promise<void> {
  const version = await chatVersion(state.dir, record.id);
  if (!version) return;

  const meta = metaOf(record);
  state.metas.set(record.id, { version, meta });
  await writeJsonAtomic(metaPath(state.dir, record.id), { version, meta } satisfies SavedMeta).catch(() => undefined);
}

/**
 * A chat's metadata without parsing its messages when the sidecar is current.
 * Falls back to reading the chat (and refreshing the sidecar) when the file
 * changed underneath it, e.g. a write by an older version or another process.
 */
export async function readMeta(
  state: WebSessionStoreState,
  id: string,
  loadRecord: () => Promise<WebSessionRecord | null>,
): Promise<WebSessionMeta | null> {
  const version = await chatVersion(state.dir, id);
  if (!version) {
    state.metas.delete(id);
    return null;
  }

  const cached = state.metas.get(id);
  if (cached?.version === version) return cached.meta;

  const saved = await readFile(metaPath(state.dir, id), 'utf8')
    .then((raw) => JSON.parse(raw) as SavedMeta)
    .catch(() => undefined);
  if (saved?.version === version && saved.meta?.id === id) {
    state.metas.set(id, saved);
    return saved.meta;
  }

  const record = await loadRecord();
  if (!record) return null;

  // Only trust what was read if the file did not change while reading it.
  if ((await chatVersion(state.dir, id)) !== version) return metaOf(record);

  const meta = metaOf(record);
  state.metas.set(id, { version, meta });
  await writeJsonAtomic(metaPath(state.dir, id), { version, meta } satisfies SavedMeta).catch(() => undefined);

  return meta;
}
