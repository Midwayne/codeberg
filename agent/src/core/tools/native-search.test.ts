import { afterEach, expect, it, vi } from 'vitest';

import { DaemonClient } from '../client.js';
import { searchCodeSource } from './search-code.js';

afterEach(() => vi.unstubAllGlobals());

it.each([true, false])('keeps search evidence compact with native expansion %s', async (native) => {
  const hit = { id: 2, repo: 'a', path: 'a.ts', snippet: 'snippet' };
  const detail = { body: 'body', truncated: false };
  const fetch = vi.fn(async (url: URL) => Response.json(url.pathname === '/search'
    ? { results: [hit], ...(native && { expansions: { 0: detail } }) }
    : { result: detail }));
  vi.stubGlobal('fetch', fetch);

  const onResults = vi.fn();
  const daemon = new DaemonClient('http://localhost');
  const tools = await searchCodeSource({ daemon, defaultK: 8, onResults }).tools();
  const execute = tools.search_code.execute!;
  const result = await execute({ query: 'foo' } as never, { messages: [], toolCallId: 'a', context: undefined });

  expect(result).toMatchObject([detail]);
  expect(onResults.mock.calls[0][0][0]).not.toHaveProperty('body');
  expect(fetch).toHaveBeenCalledTimes(native ? 1 : 2);
});
