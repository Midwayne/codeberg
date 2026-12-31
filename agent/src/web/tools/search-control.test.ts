import { once } from 'node:events';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';

import { ToolSettingsStore } from './settings.js';

const env = {
  CODEBERG_SEARCH_CONTROL_URL: 'http://127.0.0.1:41234',
  CODEBERG_SEARCH_CONTROL_TOKEN: 'private-search',
  CODEBERG_UPDATE_CONTROL_TOKEN: 'private-update',
};

let home: string;

beforeEach(async () => {
  home = await mkdtemp(join(tmpdir(), 'search-control-'));
  await writeFile(join(home, 'tool-settings.json'), JSON.stringify({ webSearch: true }));
});

afterEach(async () => {
  await rm(home, { recursive: true, force: true });
});

it('keeps private replies and transport failures out of Tools', async () => {
  const store = new ToolSettingsStore({
    home, env,
    fetch: async (_, options) => {
      if (options?.method === 'PUT') throw new Error('connection failed for private-search');

      return Response.json({ status: 'error', message: 'failed at private-update' });
    },
  });

  for (const result of [await store.current(), await store.restore()]) {
    expect(result.status).toBe('error');
    expect(result.message).toBeTruthy();
    expect(result.message).not.toContain('private-');
  }
});

it.each([env.CODEBERG_SEARCH_CONTROL_URL, 'http://127.1:41234/search'])(
  'never supplies control address %s as a search worker endpoint', async (url) => {
    const store = new ToolSettingsStore({
      home, env,
      fetch: async () => Response.json({ status: 'ready', url }),
    });

    expect(await store.environment()).toMatchObject({ CODEBERG_WEB_SEARCH_USE: 'false', CODEBERG_SEARXNG_URL: '' });
  },
);

it.each([
  new TextEncoder().encode(JSON.stringify({ status: 'starting', message: 'x'.repeat(65536) })),
  new Uint8Array([...Buffer.from('{"status":"starting","message":"'), 255, 34, 125]),
])('rejects oversized or malformed UTF-8 status bytes', async (bytes) => {
  const store = new ToolSettingsStore({ home, env, fetch: async () => new Response(bytes) });

  expect((await store.current()).status).toBe('error');
});

it('does not forward a configuration PUT through a redirect', async () => {
  const paths: string[] = [];
  const server = createServer((request, response) => {
    paths.push(request.url!);
    request.resume();

    if (request.url === '/') response.writeHead(307, { Location: '/other' });

    response.end(JSON.stringify({ status: 'starting' }));
  });

  server.listen(0, '127.0.0.1');
  await once(server, 'listening');

  try {
    const address = server.address();
    if (!address || typeof address === 'string') throw new Error('missing fixture port');

    const controls = { ...env, CODEBERG_SEARCH_CONTROL_URL: `http://127.0.0.1:${address.port}` };
    const store = new ToolSettingsStore({ home, env: controls });

    expect((await store.restore()).status).toBe('error');
    expect(paths).toEqual(['/']);
  } finally {
    server.close();
  }
});
