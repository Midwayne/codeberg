import { mkdtemp, rm } from 'node:fs/promises';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it } from 'vitest';

import { LearningService } from '../../core/learning/service.js';
import { routeExport } from './export-routes.js';

let server: Server | undefined;
let learning: LearningService | undefined;
let root = '';

afterEach(async () => {
  learning?.stop();
  await learning?.waitForCurrent();

  if (server) await new Promise<void>((resolve) => server!.close(() => resolve()));

  if (root) await rm(root, { recursive: true, force: true });
});

async function fixture() {
  root = await mkdtemp(join(tmpdir(), 'export-http-'));
  learning = new LearningService({ root, repositories: async () => [] });

  server = createServer((req, res) => {
    void routeExport(req, res, learning!, new URL(req.url!, 'http://localhost'));
  });
  await new Promise<void>((resolve) => server!.listen(0, '127.0.0.1', resolve));

  return `http://127.0.0.1:${(server.address() as AddressInfo).port}/api/learning/export`;
}

it('downloads a dataset as dated JSONL and rejects unknown types', async () => {
  const url = await fixture();

  const response = await fetch(`${url}?type=openai-chat`);
  expect(response.status).toBe(200);
  expect(response.headers.get('content-type')).toContain('application/x-ndjson');
  expect(response.headers.get('content-disposition')).toMatch(
    /codeberg-openai-chat-\d{4}-\d{2}-\d{2}\.jsonl"$/,
  );
  expect(await response.text()).toBe('');

  expect((await fetch(`${url}?type=rlvr`)).status).toBe(400);
  expect((await fetch(url, { method: 'POST' })).status).toBe(405);
});
