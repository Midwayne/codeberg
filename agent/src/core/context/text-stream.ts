import { createReadStream } from 'node:fs';
import { stat } from 'node:fs/promises';
import { StringDecoder } from 'node:string_decoder';

import { MAX_FILE_BYTES, MAX_SEGMENT_CHARS, safeCut } from './limits.js';

export interface TextSegment {
  line: number;
  column: number;
  text: string;
  end: boolean;
}

interface ScanState {
  pending: string;
  line: number;
  column: number;
}

export class ContextReadError extends Error {}

const FILE_READ_ERRORS = new Set(['EACCES', 'EPERM', 'ENOENT', 'ENOTDIR', 'EISDIR', 'ELOOP', 'EIO', 'ESTALE']);

export function isContextReadError(error: unknown): boolean {
  return error instanceof ContextReadError ||
    (error instanceof Error && FILE_READ_ERRORS.has((error as NodeJS.ErrnoException).code ?? ''));
}

/**
 * Stream bounded segments, including a final empty line after '\n'.
 * Literal searches may omit complete lines that cannot match.
 */
export async function* textSegments(
  file: string,
  signal?: AbortSignal,
  literal?: string,
): AsyncGenerator<TextSegment> {
  signal?.throwIfAborted();
  const info = await stat(file);
  if (!info.isFile() || info.size > MAX_FILE_BYTES) throw new ContextReadError();

  const state: ScanState = { pending: '', line: 1, column: 1 };
  const decoder = new StringDecoder('utf8');
  const stream = createReadStream(file, { highWaterMark: 32 * 1024, end: MAX_FILE_BYTES, signal });
  let bytes = 0;

  for await (const chunk of stream) {
    signal?.throwIfAborted();
    bytes += (chunk as Buffer).length;
    if (bytes > MAX_FILE_BYTES || (chunk as Buffer).includes(0)) throw new ContextReadError();

    yield* splitSegments(state, decoder.write(chunk as Buffer), literal);
  }

  yield* splitSegments(state, decoder.end());
  yield { line: state.line, column: state.column, text: state.pending, end: true };
}

function* splitSegments(state: ScanState, chunk: string, literal?: string): Generator<TextSegment> {
  state.pending += chunk;

  // Only skip whole lines. A previously emitted segment may still have a
  // pending match or overlap that the caller needs to clear at end of line.
  if (literal && state.column === 1 && !state.pending.includes(literal)) {
    let start = 0;
    for (let i = state.pending.indexOf('\n'); i >= 0; i = state.pending.indexOf('\n', start)) {
      state.line++;
      start = i + 1;
    }

    state.pending = state.pending.slice(start);
  }

  while (state.pending.length > 0) {
    const newline = state.pending.indexOf('\n');
    const end = newline >= 0 && newline <= MAX_SEGMENT_CHARS;
    if (!end && state.pending.length <= MAX_SEGMENT_CHARS) break;

    let cut = end ? newline : safeCut(state.pending, MAX_SEGMENT_CHARS);
    if (!end && state.pending[cut - 1] === '\r') cut--;

    const text = state.pending.slice(0, cut);
    yield { line: state.line, column: state.column, text: end ? text.replace(/\r$/, '') : text, end };
    state.pending = state.pending.slice(cut + (end ? 1 : 0));
    if (end) {
      state.line++;
      state.column = 1;
    } else {
      state.column += cut;
    }
  }
}
