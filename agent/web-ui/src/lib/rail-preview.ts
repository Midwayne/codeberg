import type { UIMessage } from 'ai';

function turn(id: string, role: UIMessage['role'], text: string): UIMessage {
  return { id, role, parts: [{ type: 'text', text }] };
}

/**
 * Seed conversation for `?preview=rail` (dev only). Tall enough that the tick
 * rail has to map prompts along a scrollable transcript.
 */
export const RAIL_PREVIEW_MESSAGES: UIMessage[] = [
  turn('u1', 'user', 'Where is chunking implemented?'),
  turn(
    'a1',
    'assistant',
    [
      'Chunking lives in the Rust backend, not the TypeScript agent.',
      '',
      '`Parsers::parse` in `backend/src/index/parsing/mod.rs` parses a file with the matching tree-sitter grammar and `code::collect` emits semantic chunks (functions, types, modules).',
      '',
      'Refresh calls that parser as it walks each project root, then publishes a snapshot that `codeberg-d` serves. The HTTP surface exposes `find_symbol` / `get_chunk` on top of those chunks.',
      '',
      'Grammars come from tree-sitter crates that Cargo fetches — they are not vendored by hand.',
    ].join('\n'),
  ),
  turn('u2', 'user', 'How does the index stay current while I edit?'),
  turn(
    'a2',
    'assistant',
    [
      'A file watcher in `backend/src/index/watch.rs` records changed paths, and the updater re-parses only those files before publishing a new snapshot.',
      '',
      'Only new chunks are embedded, and the vector index is updated in place. `/health` stays `ready: false` until the first index finishes and reports `progress` meanwhile.',
      '',
      'You can watch a live session with `make run-daemon` and `curl -s http://127.0.0.1:8080/health`.',
    ].join('\n'),
  ),
  turn(
    'u3',
    'user',
    'Can you summarize how vector search is wired, including the ONNX model path and what happens when embeddings are skipped?',
  ),
  turn(
    'a3',
    'assistant',
    [
      'Vector search is optional. The backend runs in chunk-only mode when no embedding model is configured.',
      '',
      'When `CBERG_MODEL` points at `models/jina-embeddings-v2-base-code/model.onnx` (fetch with `scripts/fetch-model.sh`) and ONNX Runtime can be loaded, `codeberg-d` embeds each chunk and caches vectors at `CBERG_INDEX_PATH`.',
      '',
      '`CBERG_INDEX_BACKEND` selects `usearch` (default), `qdrant`, or `pgvector`. The HTTP `/search` route then does ANN lookup; without a model it 501s and the agent falls back to lexical tools like `grep` and `find_symbol`.',
      '',
      'A cold embed of this repo is slow on CPU — poll `/health` until `ready` is true before searching.',
    ].join('\n'),
  ),
  turn('u4', 'user', 'And the web chat — where does useChat live?'),
  turn(
    'a4',
    'assistant',
    [
      '`useChat` is owned by `Workspace` (`agent/web-ui/src/components/workspace/workspace.tsx`), not by `Chat`. That split lets the session sidebar resume or clear the transcript without remounting the composer.',
      '',
      '`Chat` is presentational: it renders the message list, the tick rail, and the prompt input. Each completed turn is PUT to `/api/sessions/<id>` so a reload can resume the same thread.',
    ].join('\n'),
  ),
];
