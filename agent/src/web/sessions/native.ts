import { existsSync, mkdirSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { LocalWorker } from '../../core/local-worker.js';
import { hash } from '../../core/message-fingerprint.js';
import { metaOf, type WebSessionMeta } from './meta.js';
import type { WebSessionRecord } from './records.js';

interface Head {
  revision: string;
  hashes: string[];
  meta: WebSessionMeta;
}

export function openSessions(dir: string, sqlite: boolean) {
  const exists = existsSync(join(dir, 'sessions.sqlite'));
  if (!sqlite && !exists) return;

  const binary = process.env.CODEBERG_AGENT_WORKER;
  if (!binary) throw new Error('SQLite chats require CODEBERG_AGENT_WORKER. Export before switching back to JSON.');
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  if (readdirSync(dir).some((file) => file.endsWith('.json'))) {
    throw new Error('Migrate JSON chats offline before enabling SQLite. Mixed stores are unsafe.');
  }

  return new NativeSessions(new LocalWorker(dir, binary));
}

export class NativeSessions {
  private readonly heads = new Map<string, Head | null>();

  constructor(private readonly worker: LocalWorker) {}

  /** Called inside the existing per-chat write queue. External writers invalidate the revision. */
  async editing<T>(id: string, operation: () => Promise<T>): Promise<T> {
    this.heads.set(id, await this.head(id));
    try {
      return await operation();
    } finally {
      this.heads.delete(id);
    }
  }

  private head(id: string) {
    return this.worker.request<Head | null>({ op: 'head', id });
  }

  async meta(id: string) {
    // Older workers ignore metadataOnly and still return a full head.
    const row = await this.worker.request<{ meta: WebSessionMeta } | null>({ op: 'head', id, metadataOnly: true });

    return row?.meta ?? null;
  }

  async beforeUpsert(id: string, serverRunId?: string): Promise<WebSessionRecord | null> {
    const head = this.heads.get(id);
    if (!head) return null;
    if (head.meta.serverRunId && !serverRunId) return this.load(id);

    const { turns: _turns, ...meta } = head.meta;

    return { ...meta, messages: [] };
  }

  async load(id: string, offset?: number, limit?: number): Promise<WebSessionRecord | null> {
    const row = await this.worker.request<{ meta: WebSessionMeta; messages: string[] } | null>({
      op: offset == null ? 'load' : 'page', id, offset, limit,
    });
    if (!row) return null;

    const { turns: _turns, ...meta } = row.meta;

    return { ...meta, messages: row.messages.map((raw) => JSON.parse(raw)) };
  }

  list(query = '') {
    return this.worker.request<WebSessionMeta[]>({ op: 'list', query });
  }

  async save(record: WebSessionRecord) {
    const { id, messages } = record;
    const head = this.heads.get(id);
    if (head === undefined) throw new Error('Missing session revision');

    const changes = messages.flatMap((message, pos) => {
      const payload = JSON.stringify(message);
      const digest = hash(payload);
      if (head?.hashes[pos] === digest) return [];

      const folded = message.role === 'assistant' || message.role === 'user'
        ? message.parts.flatMap((part) => part.type === 'text' ? [part.text] : []).join(' ').toLocaleLowerCase()
        : '';

      return [{ pos, digest, payload, folded }];
    });

    await this.worker.request({
      op: 'save', id, revision: head?.revision, changes, count: messages.length,
      meta: metaOf(record), title: record.title.toLocaleLowerCase(),
    });
  }

  delete(id: string) {
    return this.worker.request<number>({ op: 'delete', id, revision: this.heads.get(id)?.revision });
  }
}
