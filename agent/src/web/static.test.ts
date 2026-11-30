import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, expect, it } from 'vitest';
import { serveStatic } from './static.js';

let server: Server | undefined;
let root: string | undefined;

afterEach(async () => {
  if (server) await new Promise<void>((resolve) => server!.close(() => resolve()));
  if (root) await rm(root, { recursive: true, force: true });
  server = undefined;
  root = undefined;
});

async function serve() {
  root = await mkdtemp(join(tmpdir(), 'codeberg-static-'));
  await mkdir(join(root, 'assets'));
  await writeFile(join(root, 'index.html'), '<!doctype html><title>app</title>');
  await writeFile(join(root, 'assets', 'app-new.js'), 'export {};');

  server = createServer((req, res) => void serveStatic(res, root, new URL(req.url ?? '/', 'http://x').pathname));
  await new Promise<void>((resolve) => server!.listen(0, '127.0.0.1', resolve));

  return `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
}

it('answers a build file the current build lacks with 404, never the app page', async () => {
  const base = await serve();

  const stale = await fetch(`${base}/assets/app-old.js`);

  expect(stale.status).toBe(404);
  expect(await stale.text()).not.toContain('<!doctype html>');
});

it('serves build files as immutable and the app page fresh on every visit', async () => {
  const base = await serve();

  const asset = await fetch(`${base}/assets/app-new.js`);
  const page = await fetch(`${base}/docs/models`);

  expect(asset.status).toBe(200);
  expect(asset.headers.get('cache-control')).toContain('immutable');
  expect(page.status).toBe(200);
  expect(await page.text()).toContain('<title>app</title>');
  expect(page.headers.get('cache-control')).toBe('no-cache');
});
