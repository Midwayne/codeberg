import { isRecord } from '../core/record.js';

export const MAX_BYTES = 64 * 1024;
export const VERSION = 1;

type Command =
  | { version: typeof VERSION; op: 'start'; id: number; prompt: string }
  | { version: typeof VERSION; op: 'cancel'; id: number };

export type Reply =
  | { type: 'ready' }
  | { type: 'event'; id: number; data: unknown }
  | { type: 'rejected'; id: number; code: 'busy' | 'stale_id' | 'closed' }
  | { type: 'end'; id: number; status: 'completed' | 'cancelled' | 'failed' };

export function encode(reply: Reply): Buffer {
  const json = JSON.stringify({ version: VERSION, ...reply });
  if (Buffer.byteLength(json) > MAX_BYTES) throw new Error('frame_too_large');

  return Buffer.from(json + '\n');
}

function parse(bytes: Uint8Array): Command {
  let value: unknown;
  try {
    const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    value = JSON.parse(text);
  } catch {
    throw new Error('invalid_frame');
  }

  if (!isRecord(value) || value.version !== VERSION) throw new Error('invalid_frame');

  const { id, op, prompt } = value;
  if (typeof id !== 'number' || !Number.isSafeInteger(id) || id <= 0) throw new Error('invalid_frame');

  if (op === 'cancel') return { version: VERSION, op, id };
  if (op === 'start' && typeof prompt === 'string') return { version: VERSION, op, id, prompt };

  throw new Error('invalid_frame');
}

/** Limit the unfinished line before decoding, including when no newline ever arrives. */
export async function* commands(input: AsyncIterable<Buffer> | Iterable<Buffer>): AsyncGenerator<Command> {
  const frame = Buffer.alloc(MAX_BYTES);
  let size = 0;

  for await (const chunk of input) {
    let offset = 0;
    while (offset < chunk.length) {
      const newline = chunk.indexOf(10, offset);
      const end = newline === -1 ? chunk.length : newline;

      if (size + end - offset > MAX_BYTES) throw new Error('frame_too_large');

      size += chunk.copy(frame, size, offset, end);
      if (newline === -1) break;

      yield parse(frame.subarray(0, size));
      size = 0;
      offset = newline + 1;
    }
  }

  if (size !== 0) throw new Error('invalid_frame');
}
