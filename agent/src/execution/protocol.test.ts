import { expect, it } from 'vitest';
import { commands, encode, MAX_BYTES } from './protocol.js';
import { ExecutionSlot } from './slot.js';

async function decode(...parts: Buffer[]) {
  const result = [];
  for await (const command of commands(parts)) result.push(command);

  return result;
}

const start = { version: 1, op: 'start', id: 1, prompt: 'one 🌱' } as const;
const cancel = { version: 1, op: 'cancel', id: 1 } as const;

it('reassembles a split UTF-8 prompt and separates coalesced control frames', async () => {
  const data = Buffer.from(JSON.stringify(start) + '\n' + JSON.stringify(cancel) + '\n');
  const split = data.indexOf('🌱') + 1;

  expect(await decode(data.subarray(0, split), data.subarray(split))).toEqual([start, cancel]);
});

it('bounds both directions in bytes, including a fragmented frame with no delimiter', async () => {
  const size = Buffer.byteLength(JSON.stringify({ ...start, prompt: '' }));
  const exact = { ...start, prompt: 'x'.repeat(MAX_BYTES - size) };

  expect(await decode(Buffer.from(JSON.stringify(exact) + '\n'))).toEqual([exact]);
  await expect(decode(Buffer.alloc(MAX_BYTES), Buffer.from('x'))).rejects.toThrow('frame_too_large');
  expect(() => encode({ type: 'event', id: 1, data: '🌱'.repeat(MAX_BYTES / 4) })).toThrow('frame_too_large');
});

it.each([
  JSON.stringify(start),
  'null\n',
  '{broken\n',
  JSON.stringify({ ...start, version: 2 }) + '\n',
  JSON.stringify({ ...start, id: -1 }) + '\n',
  JSON.stringify({ ...cancel, op: 'unexpected' }) + '\n',
  JSON.stringify({ ...start, prompt: [] }) + '\n',
])('rejects invalid or incomplete input %# without echoing it', async (wire) => {
  await expect(decode(Buffer.from(wire))).rejects.toThrow(/^invalid_frame$/);
});

it('rejects invalid byte sequences instead of substituting a character in the prompt', async () => {
  const wire = Buffer.from(JSON.stringify(start) + '\n');
  wire[wire.indexOf('one 🌱')] = 0xff;

  await expect(decode(wire)).rejects.toThrow(/^invalid_frame$/);
});

it('holds one slot until cleanup and prevents a delayed cancellation from reaching another turn', () => {
  const slot = new ExecutionSlot();
  const first = slot.start(1);
  if (!first.ok) throw new Error('initial admission failed');

  slot.cancel(2);
  expect(first.signal.aborted).toBe(false);

  slot.cancel(1);
  expect(first.signal.aborted).toBe(true);
  expect(slot.start(2)).toEqual({ ok: false, code: 'busy' });

  first.release();
  expect(slot.start(1)).toEqual({ ok: false, code: 'stale_id' });

  const second = slot.start(2);
  if (!second.ok) throw new Error('slot did not reopen');

  first.release();
  slot.cancel(1);
  expect(second.signal.aborted).toBe(false);
  slot.close();
  expect(second.signal.aborted).toBe(true);
  expect(slot.start(3)).toEqual({ ok: false, code: 'closed' });
});
