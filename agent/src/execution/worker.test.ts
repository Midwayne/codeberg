import { PassThrough } from 'node:stream';
import { describe, expect, it, vi } from 'vitest';
import type { UIMessage } from 'ai';

import { commands, encode, type Reply } from './protocol.js';
import { sanitizeError } from './sanitize.js';
import { ExecutionSlot } from './slot.js';
import { runWorker } from './serve.js';

async function decode(...parts: Buffer[]) {
  const result = [];

  for await (const command of commands(parts)) {
    result.push(command);
  }

  return result;
}

function readReplies(chunks: Buffer[]): Array<Reply & { version: number }> {
  const text = Buffer.concat(chunks).toString('utf8').trim();
  if (!text) return [];

  return text.split('\n').map((line) => JSON.parse(line) as Reply & { version: number });
}

function userMessage(id: string, text: string): UIMessage {
  return { id, role: 'user', parts: [{ type: 'text', text }] };
}

describe('protocol extensions', () => {
  it('parses production start, auxiliary task, and shutdown commands', async () => {
    const start = {
      version: 1,
      op: 'start',
      id: 1,
      projectId: 'p-1234567890abcdef',
      chatId: 'chat-1',
      runId: 'run-1',
      messages: [userMessage('m1', 'hello')],
      selection: { key: 'demo:agent', model: 'demo:agent', effort: 'provider-default', contextWindow: 8192 },
      daemonUrl: 'http://127.0.0.1:8080',
      home: '/tmp/codeberg-home',
    };

    const aux = {
      version: 1,
      op: 'start',
      id: 2,
      task: { kind: 'title', messages: [userMessage('m1', 'hello')] },
    };

    const shutdown = { version: 1, op: 'shutdown' };
    const wire = [start, aux, shutdown].map((item) => JSON.stringify(item) + '\n').join('');

    expect(await decode(Buffer.from(wire))).toEqual([start, aux, shutdown]);
  });

  it('rejects start commands with neither prompt, messages, nor task, or malformed fields', async () => {
    const invalidFrames = [
      { version: 1, op: 'start', id: 1 },
      { version: 1, op: 'start', id: 1, messages: 'not-an-array' },
      { version: 1, op: 'start', id: 1, prompt: 'ok', projectId: 42 },
      { version: 1, op: 'start', id: 1, prompt: 'ok', selection: 'bad' },
      { version: 1, op: 'start', id: 1, task: { kind: 'unknown' } },
      { version: 1, op: 'shutdown', id: -2 },
    ];

    for (const frame of invalidFrames) {
      await expect(decode(Buffer.from(JSON.stringify(frame) + '\n'))).rejects.toThrow(/^invalid_frame$/);
    }
  });

  it('encodes tool, usage, shutdown, and error end replies', () => {
    const tool = encode({
      type: 'tool',
      id: 1,
      data: { kind: 'tool', id: 'tc-1', name: 'grep', state: 'started', input: { pattern: 'x' } },
    });

    const usage = encode({
      type: 'usage',
      id: 1,
      data: {
        model: 'demo:agent',
        kind: 'chat',
        inputTokens: 100,
        outputTokens: 20,
        cacheReadTokens: 0,
        cacheWriteTokens: 0,
        costUsd: null,
      },
    });

    const end = encode({ type: 'end', id: 1, status: 'failed', error: 'model unavailable' });
    const shutdown = encode({ type: 'shutdown' });

    expect(JSON.parse(tool.toString('utf8'))).toMatchObject({ version: 1, type: 'tool', id: 1 });
    expect(JSON.parse(usage.toString('utf8'))).toMatchObject({ version: 1, type: 'usage', id: 1 });
    expect(JSON.parse(end.toString('utf8'))).toEqual({
      version: 1,
      type: 'end',
      id: 1,
      status: 'failed',
      error: 'model unavailable',
    });
    expect(JSON.parse(shutdown.toString('utf8'))).toEqual({ version: 1, type: 'shutdown' });
  });
});

describe('ExecutionSlot concurrency and graceful shutdown', () => {
  it('bounds concurrent turns, isolates cancels, and drains on beginShutdown', () => {
    const slots = new ExecutionSlot(2);
    const first = slots.start(1);
    const second = slots.start(2);

    expect(first.ok).toBe(true);
    expect(second.ok).toBe(true);
    expect(slots.activeCount).toBe(2);
    expect(slots.start(3)).toEqual({ ok: false, code: 'busy' });

    slots.cancel(1);
    if (!first.ok || !second.ok) throw new Error('expected leases');

    expect(first.signal.aborted).toBe(true);
    expect(second.signal.aborted).toBe(false);

    first.release();
    expect(slots.activeCount).toBe(1);

    slots.beginShutdown();
    expect(second.signal.aborted).toBe(false);
    expect(slots.start(3)).toEqual({ ok: false, code: 'closed' });

    second.release();
    expect(slots.activeCount).toBe(0);
  });
});

describe('sanitizeError', () => {
  it('redacts API keys and bearer tokens without leaking secrets', () => {
    const leaked = new Error(
      'Authorization: Bearer secret_token_12345 failed with sk-ant-api03-abcdef1234567890 and api_key=mysecret999',
    );

    const safe = sanitizeError(leaked);

    expect(safe).not.toContain('secret_token_12345');
    expect(safe).not.toContain('sk-ant-api03-abcdef1234567890');
    expect(safe).not.toContain('mysecret999');
    expect(safe).toContain('[redacted]');
  });
});

describe('runWorker end-to-end stdio execution', () => {
  it('streams events, tool observations, usage, and drains cleanly on shutdown in demo mode', async () => {
    vi.stubEnv('CODEBERG_DEMO_AGENT', '1');
    vi.stubEnv('CODEBERG_DEMO_DELAY_MS', '0');

    const input = new PassThrough();
    const output = new PassThrough();
    const chunks: Buffer[] = [];
    output.on('data', (chunk: Buffer) => chunks.push(chunk));

    let cleaned = false;
    const workerDone = runWorker({
      input,
      output,
      maxConcurrent: 2,
      onShutdown: async () => {
        cleaned = true;
      },
    });

    const startTurn = {
      version: 1,
      op: 'start',
      id: 1,
      projectId: 'p-1111111111111111',
      chatId: 'chat-1',
      runId: 'run-1',
      messages: [userMessage('m1', 'chunk')],
    };

    const titleTask = {
      version: 1,
      op: 'start',
      id: 2,
      task: { kind: 'title', messages: [userMessage('m1', 'Inspect chunk indexer')] },
    };

    input.write(JSON.stringify(startTurn) + '\n');
    input.write(JSON.stringify(titleTask) + '\n');
    input.write(JSON.stringify({ version: 1, op: 'shutdown' }) + '\n');
    input.end();

    await workerDone;
    vi.unstubAllEnvs();

    const replies = readReplies(chunks);

    expect(cleaned).toBe(true);
    expect(replies[0]).toEqual({ version: 1, type: 'ready' });
    expect(replies.some((reply) => reply.type === 'tool' && reply.id === 1 && reply.data.name === 'grep')).toBe(true);
    expect(replies.some((reply) => reply.type === 'usage' && reply.id === 1)).toBe(true);
    expect(replies.some((reply) => reply.type === 'end' && reply.id === 1 && reply.status === 'completed')).toBe(true);
    expect(replies.some((reply) => reply.type === 'event' && reply.id === 2)).toBe(true);
    expect(replies.some((reply) => reply.type === 'end' && reply.id === 2 && reply.status === 'completed')).toBe(true);
    expect(replies.at(-1)).toEqual({ version: 1, type: 'shutdown' });
  });

  it('cancels one concurrent turn without affecting its sibling and emits no shutdown ack on EOF', async () => {
    vi.stubEnv('CODEBERG_DEMO_AGENT', '1');
    vi.stubEnv('CODEBERG_DEMO_DELAY_MS', '15');

    const input = new PassThrough();
    const output = new PassThrough();
    const chunks: Buffer[] = [];
    output.on('data', (chunk: Buffer) => chunks.push(chunk));

    const workerDone = runWorker({ input, output, maxConcurrent: 2 });

    input.write(JSON.stringify({ version: 1, op: 'start', id: 1, messages: [userMessage('m1', 'think')] }) + '\n');
    input.write(JSON.stringify({ version: 1, op: 'start', id: 2, messages: [userMessage('m2', 'plain')] }) + '\n');

    await new Promise((resolve) => setTimeout(resolve, 60));

    input.write(JSON.stringify({ version: 1, op: 'cancel', id: 1 }) + '\n');

    await new Promise<void>((resolve) => {
      const check = () => {
        const replies = readReplies(chunks);
        const ends = replies.filter((reply) => reply.type === 'end');
        if (ends.length >= 2) {
          output.off('data', check);
          resolve();
        }
      };

      output.on('data', check);
      check();
    });

    input.end();
    await workerDone;
    vi.unstubAllEnvs();

    const replies = readReplies(chunks);

    expect(replies.some((reply) => reply.type === 'end' && reply.id === 1 && reply.status === 'cancelled')).toBe(true);
    expect(replies.some((reply) => reply.type === 'end' && reply.id === 2 && reply.status === 'completed')).toBe(true);
    expect(replies.some((reply) => reply.type === 'shutdown')).toBe(false);
  });
});
