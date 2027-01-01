import { createServer, type Server } from 'node:http';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createProjectRequestHandler } from '../projects.js';
import { UpdateControl } from './control.js';

let server: Server;
let base: string;
let env: NodeJS.ProcessEnv;
const bridge = vi.fn<typeof fetch>();
const build = vi.fn(async () => { throw new Error('No project or model should be needed.'); });

const ready = { state: 'ready', current: 'v2.0.1', latest: 'v2.1.0', automatic: true, progress: 1,
  notesUrl: 'https://github.com/Midwayne/codeberg/releases/tag/v2.1.0' };

beforeEach(async () => {
  env = { CODEBERG_UPDATE_CONTROL_URL: 'http://127.0.0.1:40001', CODEBERG_UPDATE_CONTROL_TOKEN: 'secret' };
  bridge.mockReset();
  server = createServer(createProjectRequestHandler({
    catalog: { version: 1, defaultId: '', legacyId: '', projects: [] },
    daemonUrl: 'http://unused', build,
    updates: new UpdateControl({ env, fetch: bridge }),
  }));
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  base = `http://127.0.0.1:${(server.address() as { port: number }).port}/api/update`;
});

afterEach(async () => {
  server.closeAllConnections();
  await new Promise<void>((resolve) => server.close(() => resolve()));
});

const post = (path: string, headers: Record<string, string> = { 'Content-Type': 'application/json' }) =>
  fetch(base + path, { method: 'POST', headers, body: '{}' });

it('reports launcher status with the private token and no project or model', async () => {
  bridge.mockResolvedValue(Response.json(ready));

  const response = await fetch(base);

  expect(response.status).toBe(200);
  expect(await response.json()).toEqual(ready);
  const [url, init] = bridge.mock.calls[0]!;
  expect(String(url)).toBe('http://127.0.0.1:40001/');
  expect(init?.headers).toEqual({ Authorization: 'Bearer secret' });
});

it('reports updates as unsupported when no launcher started the server', async () => {
  delete env.CODEBERG_UPDATE_CONTROL_URL;

  expect(await (await fetch(base)).json()).toMatchObject({ state: 'unsupported', automatic: false });
  expect(bridge).not.toHaveBeenCalled();
});

it('forwards checks, the restart version the page showed, and the launcher refusal', async () => {
  bridge.mockResolvedValueOnce(Response.json({ ...ready, state: 'checking' }));
  expect(await (await post('/check')).json()).toMatchObject({ state: 'checking' });
  expect(String(bridge.mock.calls[0]![0])).toBe('http://127.0.0.1:40001/check');

  bridge.mockResolvedValueOnce(new Response('A different update is ready. Check it, then restart.\n', { status: 409 }));
  const refused = await post('/restart');
  expect(refused.status).toBe(409);
  expect(await refused.json()).toEqual({ error: 'A different update is ready. Check it, then restart.' });

  bridge.mockResolvedValueOnce(Response.json(ready, { status: 202 }));
  const accepted = await fetch(base + '/restart', {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ version: 'v2.1.0' }),
  });
  expect(accepted.status).toBe(202);
  expect(bridge.mock.calls.at(-1)![1]?.body).toBe('{"version":"v2.1.0"}');
});

it('refuses cross-site and non-JSON restarts without reaching the launcher', async () => {
  expect((await post('/restart', { 'Content-Type': 'application/json', Origin: 'https://evil.example' })).status).toBe(403);
  expect((await post('/restart', { 'Content-Type': 'text/plain' })).status).toBe(415);
  expect((await fetch(base + '/restart')).status).toBe(405);
  expect(bridge).not.toHaveBeenCalled();
});

it('rejects a malformed or foreign-link launcher response', async () => {
  bridge.mockResolvedValueOnce(Response.json({ ...ready, notesUrl: 'https://evil.example/notes' }));
  expect((await fetch(base)).status).toBe(503);

  bridge.mockRejectedValueOnce(new Error('connection refused'));
  expect((await fetch(base)).status).toBe(503);
});

it('only exposes public status fields even when the launcher adds private diagnostics', async () => {
  const status = {
    ...ready,
    command: 'codeberg update',
    message: 'Update available',
    checkedAt: '2026-01-01T00:00:00Z',
    checking: false,
    next: 'v2.2.0',
  };

  bridge.mockResolvedValueOnce(Response.json({
    ...status,
    diagnostics: { bridge: env.CODEBERG_UPDATE_CONTROL_URL },
  }));

  expect(await (await fetch(base)).json()).toEqual(status);
});

it('keeps private control values out of status messages and restart refusals', async () => {
  const token = env.CODEBERG_UPDATE_CONTROL_TOKEN!;
  const address = env.CODEBERG_UPDATE_CONTROL_URL!;
  bridge.mockResolvedValueOnce(Response.json({ ...ready, message: `Retry with ${token}` }));

  const status = await post('/check');
  expect(status.status).toBe(503);
  expect(await status.text()).not.toContain(token);

  bridge.mockResolvedValueOnce(new Response(`Refused at ${address}`, { status: 409 }));

  const refused = await post('/restart');
  expect(refused.status).toBe(409);
  expect(await refused.text()).not.toContain(address);
});

it.each([
  ['truncated', '{"version":"v1"', 400],
  ['non-string version', '{"version":42}', 400],
  ['missing selection in nonempty object', '{"verison":"v1"}', 400],
  ['non-object', 'null', 400],
  ['oversized', JSON.stringify({ version: 'é'.repeat(2048) }), 413],
] as const)('rejects %s restart input before launcher dispatch', async (_, body, status) => {
  const response = await fetch(base + '/restart', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body,
  });

  expect(response.status).toBe(status);
  expect(bridge).not.toHaveBeenCalled();
});
