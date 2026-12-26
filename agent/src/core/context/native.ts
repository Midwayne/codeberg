import { LocalWorker } from '../local-worker.js';
import type { FileMatcher, Match } from './grep.js';
import type { ContextStore } from './store.js';
import type { TextSegment } from './text-stream.js';

const readers = new WeakMap<ContextStore, LocalWorker>();

/** Only pass paths the store already resolved. The worker rechecks its root.
 * Skill roots, long lines and older binaries use the original segmenter. */
async function scan<T>(store: ContextStore, file: string, params: object, signal?: AbortSignal) {
  const binary = process.env.CODEBERG_AGENT_WORKER;
  if (!binary) return null;

  let worker = readers.get(store);
  if (!worker) {
    worker = new LocalWorker(store.root, binary);
    readers.set(store, worker);
  }

  signal?.throwIfAborted();
  const cancel = () => worker.cancel();
  signal?.addEventListener('abort', cancel, { once: true });
  try {
    return await worker.request<T[] | null>({ op: 'context', file, ...params });
  } catch {
    signal?.throwIfAborted();

    return null;
  } finally {
    signal?.removeEventListener('abort', cancel);
  }
}

export function nativeMatches(store: ContextStore, file: string, pattern: string, limit: number, signal?: AbortSignal) {
  if (Buffer.from(pattern).toString() !== pattern || pattern.includes('\uFFFD')) return null;

  return scan<Match>(store, file, { mode: 'grep', pattern, length: pattern.length, limit }, signal);
}

export function nativePage(store: ContextStore, file: string, start: number, limit: number) {
  if (start < 200) return null;

  return scan<TextSegment>(store, file, { mode: 'read', start, limit });
}

export function nativeTail(store: ContextStore, file: string, limit: number) {
  return scan<TextSegment>(store, file, { mode: 'tail', limit });
}

// Restrict to syntax shared by JS and Rust. Native scans additionally check
// each line for ASCII so byte and UTF-16 offsets coincide.
export function nativeRegex(store: ContextStore, pattern: string, fallback: FileMatcher): FileMatcher {
  if (!process.env.CODEBERG_AGENT_WORKER || pattern.length > 256 ||
    !/^[a-zA-Z0-9 _.$*+?^\[\]-]+$/.test(pattern) || !/[.\[]/.test(pattern) ||
    pattern.includes('--') || pattern.includes('**') || pattern.includes('[[')) return fallback;

  return async function* (file, limit, signal) {
    const matches = await scan<Match>(store, file, { mode: 'regex', pattern, limit }, signal);
    if (matches) yield* matches;
    else yield* fallback(file, limit, signal);
  };
}
