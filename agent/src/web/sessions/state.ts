import { openSessions } from './native.js';
import { join } from 'node:path';
import { home } from './records.js';
import type { WebSessionMeta } from './meta.js';

/** A chat's metadata, valid while its file keeps this identity. */
export type CachedMeta = {
  version: string;
  meta: WebSessionMeta;
  /** Set only by a terminal snapshot write or a successful journal comparison. */
  savedRunId?: string;
};

export class WebSessionStoreState {
  readonly native;
  readonly dir: string;

  readonly writes = new Map<string, Promise<void>>();

  /** Chat metadata by id; a changed file (inode, size or mtime) is re-read. */
  readonly metas = new Map<string, CachedMeta>();

  constructor(dir?: string, sqlite = process.env.CODEBERG_SESSION_BACKEND === 'sqlite') {
    this.dir = dir ?? join(home(), 'web-sessions');
    this.native = openSessions(this.dir, sqlite);
  }
}
