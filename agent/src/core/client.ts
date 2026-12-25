import { normalizeSearchHit } from './search-hit.js';
import type { SearchOptions, SearchResult, ToolSpec } from './types.js';
import { sleep } from './sleep.js';

/** Default daemon HTTP port (launcher / `codeberg` default; standalone codeberg-d uses 8080). */
const DEFAULT_DAEMON_PORT = 48080;

/** Default daemon base URL when CODEBERG_DAEMON_URL is unset. */
export const DEFAULT_DAEMON_URL = `http://127.0.0.1:${DEFAULT_DAEMON_PORT}`;

interface DaemonHealth {
  pid?: number;
  ready: boolean;
  indexing?: boolean;
  progress?: { repo: string; phase: string; completed: number; total: number };
  chunks: number;
  version: string;
  vectors_enabled: boolean;
  repos?: { key: string; ready: boolean; chunks: number }[];
}

interface DaemonErrorBody {
  ok: false;
  code: string;
  message: string;
}

export class DaemonError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly status: number,
  ) {
    super(message);
    this.name = 'DaemonError';
  }
}

export class DaemonClient {
  constructor(private readonly baseUrl: string) {}

  private endpoint(path: string): URL {
    return new URL(path.replace(/^\//, ''), this.baseUrl.replace(/\/?$/, '/'));
  }

  async health(): Promise<DaemonHealth> {
    const res = await fetch(this.endpoint('/health'));
    const body = (await res.json()) as DaemonHealth & DaemonErrorBody;
    if (!res.ok) {
      throw parseError(res.status, body);
    }

    return body;
  }

  /** Poll /health until the indexer is ready or timeoutMs elapses. */
  async waitReady(timeoutMs = 60_000): Promise<DaemonHealth> {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const h = await this.health();
      if (h.ready) {
        return h;
      }

      await sleep(250);
    }
    throw new DaemonError('NOT_READY', 'daemon indexer not ready', 503);
  }

  async search(query: string, opts: SearchOptions = {}, signal?: AbortSignal): Promise<SearchResult[]> {
    return (await this.searchPage(query, opts, signal)).results;
  }

  async expandedSearch(query: string, opts: SearchOptions, signal?: AbortSignal) {
    return this.searchPage(query, opts, signal, true);
  }

  private async searchPage(query: string, opts: SearchOptions, signal?: AbortSignal, expand = false) {
    const url = this.endpoint('/search');
    if (expand) url.searchParams.set('expand', '1');
    url.searchParams.set('q', query);
    if (opts.k != null) {
      url.searchParams.set('k', String(opts.k));
    }

    if (opts.repo) {
      url.searchParams.set('repo', opts.repo);
    }

    if (opts.path_glob) {
      url.searchParams.set('path_glob', opts.path_glob);
    }

    if (opts.kind) {
      url.searchParams.set('kind', opts.kind);
    }

    if (opts.min_score != null) {
      url.searchParams.set('min_score', String(opts.min_score));
    }

    const res = await fetch(url, { signal });
    const body = (await res.json()) as {
      results: SearchResult[];
      expansions?: Record<string, { body: string; truncated: boolean }>;
    } & DaemonErrorBody;
    if (!res.ok) {
      throw parseError(res.status, body);
    }

    const results: SearchResult[] = [];
    const expanded = body.expansions && new Map<number, { body: string; truncated: boolean }>();
    body.results.forEach((raw, i) => {
      const hit = normalizeSearchHit(raw);
      if (!hit) return;

      const detail = body.expansions?.[i];
      if (detail) expanded?.set(results.length, detail);
      results.push(hit);
    });

    return { results, expanded };
  }

  async listTools(): Promise<ToolSpec[]> {
    const res = await fetch(this.endpoint('/tools'));
    const body = (await res.json()) as {
      tools: {
        name: string;
        description: string;
        schema: Record<string, unknown>;
      }[];
    } & DaemonErrorBody;

    if (!res.ok) {
      throw parseError(res.status, body);
    }

    return body.tools.map((t) => ({
      name: t.name,
      description: t.description,
      schema: t.schema,
    }));
  }

  async callTool(name: string, args: Record<string, unknown>, signal?: AbortSignal): Promise<unknown> {
    const res = await fetch(this.endpoint('/tools/call'), {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name, args }),
      ...(signal ? { signal } : {}),
    });

    const body = (await res.json()) as { result: unknown } & DaemonErrorBody;
    if (!res.ok) {
      throw parseError(res.status, body);
    }

    return body.result;
  }
}

function parseError(status: number, body: DaemonErrorBody | { message?: string }): DaemonError {
  if ('code' in body && body.code) {
    return new DaemonError(body.code, body.message, status);
  }

  return new DaemonError('DAEMON_ERROR', String(body.message ?? status), status);
}
