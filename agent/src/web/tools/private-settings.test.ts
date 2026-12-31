import { once } from 'node:events';
import { access, mkdtemp, rm } from 'node:fs/promises';
import { createServer, type Server, type ServerResponse } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';

import { PrivateToolSettings } from './private-settings.js';

let home: string;
let server: Server;
let store: PrivateToolSettings;
let respond: (response: ServerResponse) => void;
let commands: unknown[];

const snapshot = {
  browserUse: true, browserVision: false, proactive: false, webSearch: false,
  allowed: true, provider: 'unavailable', status: 'disabled',
};

beforeEach(async () => {
  home = await mkdtemp(join(tmpdir(), 'tools-'));
  commands = [];
  respond = (response) => response.end(JSON.stringify(snapshot));
  server = createServer(async (request, response) => {
    let body = '';
    for await (const part of request) body += part;

    commands.push([request.method, request.url, JSON.parse(body)]);
    respond(response);
  });

  server.listen(join(home, 't.sock'));
  await once(server, 'listening');
  store = new PrivateToolSettings(join(home, 'w.sock'), home);
});

afterEach(async () => {
  server.closeAllConnections();
  await new Promise<void>((resolve) => server.close(() => resolve()));
  await rm(home, { recursive: true, force: true });
});

it('keeps a browser-supplied action inside the change and never falls back after a lost reply', async () => {
  const change = { action: 'environment', browserUse: false };
  respond = (response) => response.destroy();

  await expect(store.update(change)).rejects.toMatchObject({ status: 503 });
  expect(commands).toEqual([['POST', '/tools', { action: 'update', change }]]);
  await expect(access(join(home, 'tool-settings.json'))).rejects.toMatchObject({ code: 'ENOENT' });
});

it('refuses oversized, malformed or private snapshot fields even alongside valid preferences', async () => {
  for (const value of [
    { ...snapshot, CODEBERG_SEARXNG_URL: 'private' },
    { ...snapshot, message: 'x'.repeat(100000) },
    { ...snapshot, proactive: 'on' },
  ]) {
    respond = (response) => response.end(JSON.stringify(value));
    await expect(store.current()).rejects.toMatchObject({ status: 503 });
  }
});

it('keeps the original settings path and disables optional tools on unsafe turn responses', async () => {
  const safe = {
    CODEBERG_BROWSER_SETTINGS_PATH: join(home, 'tool-settings.json'),
    CODEBERG_WEB_SEARCH_USE: 'false',
    CODEBERG_SEARXNG_URL: '',
    CODEBERG_BROWSER_USE: 'false',
    CODEBERG_BROWSER_VISION: 'false',
    CODEBERG_PROACTIVE_USE: 'false',
  };

  const enabled = { ...safe, CODEBERG_BROWSER_USE: 'true' };
  for (const invalid of [
    { ...enabled, PATH: '/unexpected' },
    { ...enabled, CODEBERG_BROWSER_SETTINGS_PATH: '/other' },
    { ...enabled, CODEBERG_WEB_SEARCH_USE: 'yes' },
    { ...enabled, CODEBERG_SEARXNG_URL: 'stale' },
  ]) {
    respond = (response) => response.end(JSON.stringify(invalid));
    expect(await store.environment()).toEqual(safe);
  }

  respond = (response) => response.end(JSON.stringify(enabled));
  expect(await store.environment()).toEqual(enabled);
});

it('preserves a rejected update and skips dispatch for an already cancelled read', async () => {
  respond = (response) => response.writeHead(400).end(JSON.stringify({ code: 'invalid_tool_change', message: 'fixture' }));
  await expect(store.update({})).rejects.toMatchObject({ status: 400, message: 'fixture' });

  const signal = AbortSignal.abort();
  await expect(store.current(signal)).rejects.toThrow();
  expect(commands).toHaveLength(1);
});
