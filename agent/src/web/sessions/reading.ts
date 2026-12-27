import { readFile, readdir } from 'node:fs/promises';
import { Semaphore } from '../../core/semaphore.js';
import { messageSearchHits } from '../../core/session-search.js';
import { hasBlobs, restore } from './blobs.js';
import { chatPath, readMeta, summaryOf, type WebSessionMeta } from './meta.js';
import type { WebSessionRecord, WebSessionSearchResult, WebSessionSummary } from './records.js';
import { pinnedChatTitles, searchPinnedMessages, type ChatSearchScope } from './scoped-search.js';
import type { WebSessionStoreState } from './state.js';

const MAX_SEARCH_RESULTS = 100;
const METADATA_BATCH_SIZE = 16;

type Page = { offset: number; limit: number };

export async function load(
  state: WebSessionStoreState,
  id: string,
  page?: Page,
): Promise<WebSessionRecord | null> {
  return readRecord(state, id, page ?? 'full');
}

/** For metadata-only operations. Messages may contain unresolved blob references. */
export function loadStored(state: WebSessionStoreState, id: string) {
  return readRecord(state, id, 'stored');
}

async function readRecord(
  state: WebSessionStoreState,
  id: string,
  mode: 'full' | 'search' | 'stored' | Page,
): Promise<WebSessionRecord | null> {
  if (state.native) {
    return typeof mode === 'object'
      ? state.native.load(id, mode.offset, mode.limit)
      : state.native.load(id);
  }

  try {
    const raw = await readFile(chatPath(state.dir, id), 'utf8');
    const record = JSON.parse(raw) as WebSessionRecord;

    // Select the requested messages before restoring potentially large attachments.
    if (typeof mode === 'object') {
      const start = Math.max(0, mode.offset);
      const count = Math.min(400, Math.max(1, mode.limit));

      record.messages = record.messages.slice(start, start + count);
    }

    if (mode === 'stored' || !hasBlobs(raw)) return record;

    if (mode === 'search') {
      // Preserve message positions for fallback IDs, but skip attachments, tools and reasoning.
      record.messages = record.messages.map(({ id, role, parts }) => ({
        id,
        role,
        parts: role === 'assistant' || role === 'user'
          ? parts.filter((part) => part.type === 'text').map(({ type, text }) => ({ type, text }))
          : [],
      }));
    }

    return await restore(state.dir, id, record);
  } catch {
    return null;
  }
}

/** A chat's title, flags and turn count without reading its messages when avoidable. */
export function meta(state: WebSessionStoreState, id: string): Promise<WebSessionMeta | null> {
  if (state.native) return state.native.meta(id);

  // Counting turns only needs the message roles, which stay in the chat file.
  return readMeta(state, id, () => loadStored(state, id));
}

export async function list(state: WebSessionStoreState, query = ''): Promise<WebSessionSummary[]> {
  const needle = query.trim().toLocaleLowerCase();
  const metas = await allMetas(state, needle);
  if (!needle) return metas.map(summaryOf);

  const summaries: WebSessionSummary[] = [];
  await eachMatch(state, metas, needle, (found) => {
    summaries.push(summaryOf(found));
  });

  return summaries;
}

export async function search(
  state: WebSessionStoreState,
  query: string,
  scope: ChatSearchScope = 'all',
): Promise<WebSessionSearchResult[]> {
  const needle = query.trim().toLocaleLowerCase();
  if (scope === 'pinned-messages') {
    return searchPinnedMessages(
      await allMetas(state, needle),
      query,
      (id) => readRecord(state, id, 'search'),
      MAX_SEARCH_RESULTS,
    );
  }

  const candidates = await allMetas(state, needle);
  const metas = scope === 'pinned-chats' ? candidates.filter((found) => found.pinned) : candidates;
  if (!needle) return scope === 'pinned-chats' ? pinnedChatTitles(metas) : [];

  const results: WebSessionSearchResult[] = [];
  await eachMatch(state, metas, needle, (found, record) => {
    const summary = summaryOf(found);
    if (found.title.toLocaleLowerCase().includes(needle)) {
      results.push({ ...summary, role: 'title', snippet: found.title });
    }

    for (const hit of messageSearchHits(record.messages, query)) {
      results.push({ ...summary, ...hit });
      if (results.length >= MAX_SEARCH_RESULTS) break;
    }

    return results.length >= MAX_SEARCH_RESULTS;
  });

  return results;
}

/**
 * Every chat's metadata, newest first. The sidebar list runs after every save,
 * so this re-reads only chats whose files changed (other processes included).
 */
async function allMetas(state: WebSessionStoreState, query = ''): Promise<WebSessionMeta[]> {
  if (state.native) return state.native.list(query);

  const ids = await chatIds(state);
  const metas: WebSessionMeta[] = [];

  // Overlap small metadata reads, but only rebuild one potentially large transcript at a time.
  const rebuilds = new Semaphore(1);
  for (let index = 0; index < ids.length; index += METADATA_BATCH_SIZE) {
    const batch = ids.slice(index, index + METADATA_BATCH_SIZE);
    const rows = await Promise.all(batch.map((id) => readMeta(state, id, () => loadStored(state, id), rebuilds)));

    // Keep directory order for ties in the stable sort.
    for (const row of rows) {
      if (row) metas.push(row);
    }
  }

  const present = new Set(ids);
  for (const id of state.metas.keys()) {
    if (!present.has(id)) state.metas.delete(id);
  }

  return metas.sort((a, b) => b.updatedAt - a.updatedAt);
}

/**
 * Visits matching chats newest first, reading one chat's messages at a time so
 * a search never holds more than one chat in memory. A visitor returning true stops.
 */
async function eachMatch(
  state: WebSessionStoreState,
  metas: WebSessionMeta[],
  needle: string,
  visit: (found: WebSessionMeta, record: WebSessionRecord) => boolean | void,
): Promise<void> {
  for (const found of metas) {
    const record = await readRecord(state, found.id, 'search');
    if (!record) continue;

    const matches = found.title.toLocaleLowerCase().includes(needle) ||
      messageSearchHits(record.messages, needle).length > 0;
    if (matches && visit(found, record)) return;
  }
}

async function chatIds(state: WebSessionStoreState): Promise<string[]> {
  const files = await readdir(state.dir).catch(() => [] as string[]);

  return files.filter((file) => file.endsWith('.json')).map((file) => file.slice(0, -'.json'.length));
}
