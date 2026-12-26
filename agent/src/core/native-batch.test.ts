import { NativeBatch, lookupScope } from './native-batch.js';
import { batchTool } from './tools/batch.js';
import { withToolTimeouts } from './tools/timeout.js';
import { daemonToolSource } from './tools/daemon.js';
import { recordToolExecutions } from './runs/tools.js';
import type { ContextStore } from './context/store.js';
import { afterEach, expect, it, vi } from 'vitest';
import { DaemonClient } from './client.js';

afterEach(() => vi.unstubAllGlobals());

it('coalesces advertised lookups and preserves individual errors', async () => {
  const fetch = vi.fn(async (url: URL) => Response.json(url.pathname === '/tools'
    ? { tools: [], batch: ['get_chunk'] }
    : { results: [{ result: 'ok' }, { status: 404, code: 'NOT_FOUND', message: 'missing' }] }));
  vi.stubGlobal('fetch', fetch);

  const client = new DaemonClient('http://localhost');
  await client.listTools();
  const results = await Promise.allSettled([1, 2].map((id) => client.callTool('get_chunk', { id })));

  expect(fetch).toHaveBeenCalledTimes(2);
  expect(results).toMatchObject([{ value: 'ok' }, { reason: { code: 'NOT_FOUND' } }]);
});

it('groups timeout-wrapped lookups only within their own model batch', async () => {
  const fetch = vi.fn(async (url: URL, init?: RequestInit) => {
    if (url.pathname === '/tools') return Response.json({
      batch: ['file_outline'], tools: [{ name: 'file_outline', description: '', schema: { type: 'object' } }],
    });
    const body = JSON.parse(String(init?.body));

    return Response.json({ results: body.calls?.map(({ args }: { args: unknown }) => ({ result: args })) });
  });
  vi.stubGlobal('fetch', fetch);
  const daemon = new DaemonClient('http://localhost');
  const timed = withToolTimeouts(await daemonToolSource({ daemon }).tools(), 600_000);
  const { batch } = batchTool(recordToolExecutions(timed), {} as ContextStore);
  const run = (id: string) => batch.execute!({
    calls: [1, 2].map((i) => ({ tool: 'file_outline', args: { path: id + i } })),
  } as never, { toolCallId: id, messages: [], context: undefined });

  const results = await Promise.all([run('a'), run('b')]);
  expect(fetch.mock.calls.map(([url]) => url.pathname)).toEqual(['/tools', '/tools/batch', '/tools/batch']);
  expect(results).toEqual(['a', 'b'].map((id) =>
    [1, 2].map((i) => ({ tool: 'file_outline', result: { path: id + i } }))));
});

it.each([false, true])('keeps a shared request alive until all callers cancel (all=%s)', async (all) => {
  const first = new AbortController();
  const second = new AbortController();
  const call = { name: 'file_outline', args: {} };
  let afterFirst: boolean | undefined;
  const send = vi.fn(async (_calls: unknown[], signal?: AbortSignal) => {
    first.abort('first');
    afterFirst = signal?.aborted;
    if (all) second.abort('second');

    return [afterFirst, signal?.aborted].map((value) => ({ status: 'fulfilled' as const, value }));
  });
  const batch = new NativeBatch(send);
  const results = await lookupScope.run({}, () => Promise.allSettled([
    batch.enqueue(call, first.signal), batch.enqueue(call, second.signal),
  ]));

  expect(send).toHaveBeenCalledTimes(1);
  expect(afterFirst).toBe(false);
  expect(send.mock.calls[0][1]?.aborted).toBe(all);
  expect(results).toMatchObject([{ reason: 'first' }, all ? { reason: 'second' } : { value: false }]);
});

it('drops expired lookups before sending a batch', async () => {
  const call = { name: 'file_outline', args: {} };
  const send = vi.fn(async (_calls: unknown[]) => [{ status: 'fulfilled' as const, value: 'ok' }]);
  const batch = new NativeBatch(send);
  const results = await lookupScope.run({}, () => Promise.allSettled([
    batch.enqueue(call, AbortSignal.abort('expired')), batch.enqueue(call),
  ]));

  expect(send.mock.calls[0][0]).toEqual([call]);
  expect(results).toMatchObject([{ reason: 'expired' }, { value: 'ok' }]);
});
