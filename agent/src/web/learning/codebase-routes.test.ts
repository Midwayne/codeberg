import { mkdtemp, rm } from 'node:fs/promises';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it, vi } from 'vitest';

import { HttpError } from '../../core/http-error.js';
import { LearningService } from '../../core/learning/service.js';
import { routeCodebase } from './codebase-routes.js';

let server: Server | undefined;
let learning: LearningService | undefined;
let root = '';

afterEach(async () => {
  learning?.stop();
  await learning?.waitForCurrent();

  if (server) await new Promise<void>((resolve) => server!.close(() => resolve()));

  if (root) await rm(root, { recursive: true, force: true });
});

async function fixture(study: () => Promise<never>) {
  root = await mkdtemp(join(tmpdir(), 'codebase-http-'));
  learning = new LearningService({ root, repositories: async () => [], codebaseStudy: { study } });

  server = createServer((req, res) => {
    routeCodebase(req, res, learning!, new URL(req.url!, 'http://localhost')).catch((error: unknown) => {
      res.writeHead(error instanceof HttpError ? error.status : 500).end(String(error));
    });
  });
  await new Promise<void>((resolve) => server!.listen(0, '127.0.0.1', resolve));

  return `http://127.0.0.1:${(server.address() as AddressInfo).port}/api/learning/codebase`;
}

it('starts a study only once opted in and from this origin, and redacts a failure before showing it', async () => {
  const url = await fixture(async () => { throw new Error('401 from provider: key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789'); });
  const post = (origin = new URL(url).origin) => fetch(url, { method: 'POST', headers: { Origin: origin, 'Content-Type': 'application/json' }, body: '{}' });

  expect((await post()).status).toBe(409);

  await learning!.updateSettings({ codebaseLearnings: true });
  expect((await post('https://evil.example')).status).toBe(403);
  expect((await post()).status).toBe(202);

  await vi.waitFor(async () => expect((await (await fetch(url)).json()).status).toBe('failed'));
  const shown = await (await fetch(url)).json();

  expect(shown.error).toContain('401 from provider');
  expect(shown.error).not.toContain('abcdefghijklmnopqrstuvwxyz0123456789');
});
