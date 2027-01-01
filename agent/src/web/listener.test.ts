import { once } from 'node:events';
import { chmod, mkdtemp, rm } from 'node:fs/promises';
import { createServer, get } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { expect, it } from 'vitest';

import { sameOrigin } from './http.js';
import { listenWeb, webProtocol } from './listener.js';

it('serves a streaming request on the private socket with the original browser origin', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'cb-web-'));
  const socketPath = join(directory, 'web.sock');
  const server = createServer((request, response) => {
    response.writeHead(sameOrigin(request) ? 200 : 403);
    response.write('first');
  });

  try {
    listenWeb(server, 48088, socketPath);
    await once(server, 'listening');

    expect(server.address()).toBe(socketPath);

    const headers = { Host: '127.0.0.1:48088', Origin: 'http://127.0.0.1:48088' };
    const request = get({ socketPath, headers });
    const [response] = await once(request, 'response');

    expect(response.statusCode).toBe(200);
    const [chunk] = await once(response, 'data');
    expect(chunk.toString()).toBe('first');

    request.destroy();
    await once(request, 'close');
  } finally {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    await rm(directory, { recursive: true, force: true });
  }
});

it('refuses a private listener outside an owner-only directory', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'cb-web-'));
  const server = createServer();

  try {
    await chmod(directory, 0o755);

    expect(() => listenWeb(server, 48088, join(directory, 'web.sock'))).toThrow();
    expect(server.listening).toBe(false);
  } finally {
    server.close();
    await rm(directory, { recursive: true, force: true });
  }
});

it('rejects missing and oversized private paths before binding any listener', () => {
  const server = createServer();

  for (const path of ['', '/' + 'é'.repeat(52)]) {
    expect(() => listenWeb(server, 48088, path)).toThrow();
    expect(server.listening).toBe(false);
  }
});

it('rejects a misplaced writer flag instead of silently retaining the agent writer', () => {
  const socket = ['--web-socket-v1', '/private/web.sock'];
  const projects = [...socket, '--local-projects-v1'];
  const writer = '--model-writer-v1';

  expect(() => webProtocol([...socket, writer])).toThrow();
  expect(() => webProtocol([...projects, writer])).toThrow();
  expect(webProtocol([...projects, '--model-catalog-v1', writer])).toEqual({
    socket: socket[1],
    projects: true,
    catalog: true,
    writer: true,
  });
});

it('delegates Tools only after the private model writer and refuses ambiguous options', () => {
  const socket = ['--web-socket-v1', '/private/web.sock'];
  const catalog = [...socket, '--local-projects-v1', '--model-catalog-v1'];
  const writer = [...catalog, '--model-writer-v1'];
  const tools = '--tools-owner-v1';

  expect(() => webProtocol([tools])).toThrow();
  expect(() => webProtocol([...socket, tools])).toThrow();
  expect(() => webProtocol([...catalog, tools])).toThrow();
  expect(() => webProtocol([...writer, tools, tools])).toThrow();

  expect(webProtocol([...writer, tools])).toMatchObject({ socket: socket[1], writer: true, tools: true });
});
