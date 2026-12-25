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
