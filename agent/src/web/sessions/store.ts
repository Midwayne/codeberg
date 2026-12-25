import { remove, removeOlder } from './deletion.js';
import type { WebSessionMeta } from './meta.js';
import { setMessagePin } from './message-pins.js';
import type { ChatSearchScope } from './scoped-search.js';
import { list, load, meta, search } from './reading.js';
import type { WebSessionRecord, WebSessionSearchResult, WebSessionSummary } from './records.js';
import { WebSessionStoreState } from './state.js';
import { retitle } from './retitle.js';
import { markRead, rename, save, setFlags, setModel, upsert } from './writing.js';
import type { ModelSelection } from '../../core/model-types.js';

/**
 * File-backed store of browser chat sessions under `<CODEBERG_HOME>/web-sessions/`,
 * JSON by default, or a local SQLite worker for migrated stores.
 * Legacy file errors are swallowed where that keeps the UI usable (a corrupt file must not hide
 * the other sessions or break the live chat).
 *
 * Persists the browser's native UI-message format so resume remains lossless.
 */
export class WebSessionStore {
  private readonly state: WebSessionStoreState;

  constructor(dir?: string, sqlite?: boolean) {
    this.state = new WebSessionStoreState(dir, sqlite);
  }

  get dir(): string {
    return this.state.dir;
  }

  save(record: WebSessionRecord): Promise<void> {
    return save(this.state, record);
  }

  /** Message saves preserve metadata even if a pin/archive action overlaps a turn. */
  upsert(input: Parameters<typeof upsert>[1]): Promise<WebSessionRecord> {
    return upsert(this.state, input);
  }

  setFlags(
    id: string,
    flags: { pinned?: boolean; archived?: boolean },
  ): Promise<WebSessionRecord | null> {
    return setFlags(this.state, id, flags);
  }

  /**
   * Pins or unpins one message; the chat's pinned ids, or null when the chat is missing.
   * An id not in the saved messages is accepted, since a just-finished reply may not be
   * saved yet; the next message save drops it if that message never arrives.
   */
  setMessagePin(id: string, messageId: string, pinned: boolean): Promise<string[] | null> {
    return setMessagePin(this.state, id, messageId, pinned);
  }

  /** A chat-specific model, or `null` to follow the default again. */
  setModel(id: string, model: ModelSelection | null): Promise<WebSessionRecord | null> {
    return setModel(this.state, id, model);
  }

  /** The user has seen the latest reply; the sidebar stops marking the chat unread. */
  markRead(id: string): Promise<WebSessionRecord | null> {
    return markRead(this.state, id);
  }

  /** A renamed title survives later message saves. */
  rename(id: string, title: string): Promise<WebSessionRecord | null> {
    return rename(this.state, id, title);
  }

  /** A title from run `runId`, made from the questions fingerprinted as `questions`; a later rename still replaces it. */
  retitle(id: string, title: string, runId: string, questions: string): Promise<WebSessionRecord | null> {
    return retitle(this.state, id, title, runId, questions);
  }

  async page(id: string, offset: number, limit = 100) {
    if (this.state.native) return this.state.native.load(id, offset, limit);

    const record = await this.load(id);
    const start = Math.max(0, offset);

    return record && { ...record, messages: record.messages.slice(start, start + Math.min(400, Math.max(1, limit))) };
  }

  load(id: string): Promise<WebSessionRecord | null> {
    return load(this.state, id);
  }

  /** Title, flags and run id without the messages; prefer this when messages are not needed. */
  meta(id: string): Promise<WebSessionMeta | null> {
    return meta(this.state, id);
  }

  /** All sessions, newest first. Corrupt/unreadable files are skipped. */
  list(query = ''): Promise<WebSessionSummary[]> {
    return list(this.state, query);
  }

  /** Message-level results across active and archived sessions, newest chats first, within `scope`. */
  search(query: string, scope?: ChatSearchScope): Promise<WebSessionSearchResult[]> {
    return search(this.state, query, scope);
  }

  remove(id: string): Promise<void> {
    return remove(this.state, id);
  }

  /** Recheck age and pins inside the same serialization used by saves. */
  removeOlder(id: string, cutoff: number): Promise<number | undefined> {
    return removeOlder(this.state, id, cutoff);
  }
}

export type { WebSessionMeta } from './meta.js';
export type { WebSessionRecord, WebSessionSearchResult, WebSessionSummary } from './records.js';

export { isValidSessionId, normalizeSessionTitle } from './records.js';
export { readSearchScope, type ChatSearchScope } from './scoped-search.js';
