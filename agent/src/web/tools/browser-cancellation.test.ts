import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { request, type Server } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { browserConfig } from '../../core/browser/config.js';
import { runBrowserTask } from '../../core/browser/runner.js';
import { closeBrowserSessions } from '../../core/browser/sessions.js';
import { writeFakeBrowserWorker } from '../../core/browser/test-fixtures.js';
import { listenBrowserCancellation } from './browser-cancellation.js';

let home: string;
let server: Server;
let socketPath: string;

beforeEach(async () => {
  home = await mkdtemp(join(tmpdir(), 'cancel-'));
  socketPath = join(home, 'c.sock');
  server = await listenBrowserCancellation(socketPath, home);
});

afterEach(async () => {
  server?.close();
  await closeBrowserSessions();
  await rm(home, { recursive: true, force: true });
});

function send(path = '/cancel', method = 'POST', headers = {}, body = '') {
  return new Promise<number | undefined>((resolve, reject) => {
    const call = request({ socketPath, path, method, headers }, (response) => {
      response.resume();
      response.once('end', () => resolve(response.statusCode));
    });

    call.once('error', reject);
    call.end(body);
  });
}

async function worker(root: string) {
  const uv = await writeFakeBrowserWorker(root);

  return browserConfig({
    ...process.env,
    CODEBERG_HOME: root,
    CODEBERG_BROWSER_USE: 'true',
    CODEBERG_BROWSER_UV: uv,
    CODEBERG_BROWSER_SETTINGS_PATH: join(root, 'tool-settings.json'),
  }, 'openai:test-model');
}

async function state(root: string) {
  return JSON.parse(await readFile(join(root, 'lifecycle'), 'utf8'));
}

it('acknowledges only after active work stops and leaves another home running', async () => {
  const other = await mkdtemp(join(home, 'other-'));
  await runBrowserTask(await worker(other), 'Read', undefined, { keep_open: true });

  const active = runBrowserTask(await worker(home), 'wait');
  const stopped = expect(active).rejects.toThrow('cancelled');
  await vi.waitFor(async () => expect((await state(home)).tasks).toContain('wait'), { timeout: 5000 });

  const hold = join(home, 'hold-close');
  await writeFile(hold, '');
  let acknowledged = false;
  const pending = send().then((status) => {
    acknowledged = true;

    return status;
  });

  try {
    await vi.waitFor(async () => expect((await state(home)).state).toBe('closing'), { timeout: 4000 });
    expect(acknowledged).toBe(false);
  } finally {
    await rm(hold);
    await stopped;
  }

  expect(await pending).toBe(204);
  expect((await state(home)).state).toBe('closed');
  expect((await state(other)).state).toBe('created');
});

it('rejects browser origins, routing overrides and payloads without closing retained sessions', async () => {
  await runBrowserTask(await worker(home), 'Read', undefined, { keep_open: true });

  expect(await send('/cancel', 'GET')).toBe(404);
  expect(await send('/cancel?home=other')).toBe(404);
  expect(await send('/cancel', 'POST', { Origin: 'null' })).toBe(400);
  expect(await send('/cancel', 'POST', {}, '{}')).toBe(400);
  expect(await send('/cancel', 'POST', { 'Transfer-Encoding': 'chunked' })).toBe(400);
  expect((await state(home)).state).toBe('created');

  expect(await send()).toBe(204);
  expect((await state(home)).state).toBe('closed');
  expect(await send()).toBe(204);
});

it('refuses a missing socket instead of binding a TCP port', async () => {
  await expect(listenBrowserCancellation('', home)).rejects.toThrow();
});
