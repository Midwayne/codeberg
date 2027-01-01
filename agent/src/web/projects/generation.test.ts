import { once } from 'node:events';
import { createServer, type RequestListener } from 'node:http';
import type { AddressInfo } from 'node:net';
import { afterEach, expect, it } from 'vitest';

import { createProjectRequestHandler } from '../projects.js';

const first = { id: 'p-0000000000000001', name: 'First', roots: [{ key: 'one', root: '/one' }] };
const other = { id: 'p-0000000000000002', name: 'Second', roots: [{ key: 'two', root: '/two' }] };
const catalog = { version: 1 as const, defaultId: first.id, legacyId: '', projects: [first] };

const servers = new Set<ReturnType<typeof createServer>>();

async function listen(handler: RequestListener) {
  const server = createServer(handler);
  servers.add(server);
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');

  return `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
}

afterEach(async () => {
  for (const server of servers) {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
  }

  servers.clear();
});

async function start(daemonUrl: string, localProjects: boolean) {
  const base = await listen(createProjectRequestHandler({
    catalog,
    daemonUrl,
    localProjects,
    build: async (project) => async (_, res) => {
      res.end(project.id);
    },
  }));

  return (generation: string, project?: string) => fetch(base + '/api/sessions', {
    headers: {
      'x-codeberg-catalog-generation': generation,
      ...(project ? { 'x-codeberg-project': project } : {}),
    },
  });
}

it('shares a refresh across two selections and retries a failed generation before routing', async () => {
  let calls = 0;
  const daemon = await listen((_, res) => {
    calls++;
    if (calls === 2) {
      res.writeHead(503);
      res.end(JSON.stringify({ message: 'unavailable' }));

      return;
    }

    const projects = calls === 1 ? [first, other] : [other];
    res.end(JSON.stringify({ ...catalog, defaultId: other.id, projects }));
  });

  const request = await start(daemon, true);
  const tabs = await Promise.all([request('1', first.id), request('1')]);

  expect(await Promise.all(tabs.map((response) => response.text()))).toEqual([first.id, other.id]);
  expect(calls).toBe(1);

  expect((await request('2', first.id)).status).toBe(503);
  expect((await request('2', first.id)).status).toBe(404);
  expect(await (await request('2')).text()).toBe(other.id);
  expect(calls).toBe(3);
});

it('ignores browser-supplied generations on the direct listener', async () => {
  const request = await start('http://unused.invalid', false);

  expect(await (await request('1')).text()).toBe(first.id);
});
