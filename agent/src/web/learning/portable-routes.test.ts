import { access, mkdtemp, rm } from 'node:fs/promises';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it, vi } from 'vitest';

import { HttpError } from '../../core/http-error.js';
import { LearningService } from '../../core/learning/service.js';
import { routePortable } from './portable-routes.js';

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
  root = await mkdtemp(join(tmpdir(), 'portable-http-'));
  learning = new LearningService({ root, repositories: async () => [] });

  server = createServer((req, res) => {
    routePortable(req, res, learning!, new URL(req.url!, 'http://localhost')).catch(
      (error: unknown) => {
        res.writeHead(error instanceof HttpError ? error.status : 500).end(String(error));
      },
    );
  });
  await new Promise<void>((resolve) => server!.listen(0, '127.0.0.1', resolve));

  await learning.profile.update(() => [
    {
      id: 'profile-usd',
      kind: 'convention',
      statement: 'Amounts are in USD.',
      evidence: 'amounts are in USD',
      source_interactions: [],
      created_at: '2026-01-01',
      updated_at: '2026-01-01',
    },
  ]);

  return `http://127.0.0.1:${(server.address() as AddressInfo).port}/api/learning/portable`;
}

it('serves the pack as markdown or JSON only after the user opts in', async () => {
  const url = await fixture();

  expect((await fetch(url)).status).toBe(409);

  await learning!.updateSettings({ portable: true, portableNotes: true });

  expect((await fetch(`${url}?format=yaml`)).status).toBe(400);
  await expect(access(learning!.portable.files.markdownPath)).rejects.toThrow();

  const markdown = await fetch(url);
  expect(markdown.headers.get('content-type')).toContain('text/markdown');
  expect(markdown.headers.get('content-disposition')).toMatch(/codeberg-memory-.*\.md"$/);
  expect(await markdown.text()).toContain('- Amounts are in USD. (convention)');

  const json = await (await fetch(`${url}?format=json`)).json();
  expect(json).toMatchObject({ record_type: 'codeberg_portable_memory', entries: [], pending: 0 });

  await learning!.portable.files.removePack();
  const status = await (await fetch(`${url}/status`)).json();
  await expect(access(learning!.portable.files.markdownPath)).rejects.toThrow();
  expect(status).toMatchObject({ entries: 0, notes: 1, pending: 0 });
  expect(status.stalled).toBeUndefined();

  const backfill = await learning!.queue.enqueuePortableBackfill();
  await learning!.queue.claim('rewrite_portable');
  await learning!.queue.fail({ ...backfill, status: 'processing' }, 'PERMANENT_ERROR', 'disk full');
  // Nothing waits, so a failed job is not reported as stalled.
  expect((await (await fetch(`${url}/status`)).json()).stalled).toBeUndefined();

  const assemble = learning!.portable.assemble.bind(learning!.portable);
  vi.spyOn(learning!.portable, 'assemble').mockImplementation(async () => ({
    ...(await assemble()),
    pending: 2,
  }));
  expect((await (await fetch(`${url}/status`)).json()).stalled).toEqual({
    error: 'disk full',
    outage: false,
  });
  expect(status.markdown_path).toMatch(/portable[\\/]memory\.md$/);

  expect((await fetch(url, { method: 'POST' })).status).toBe(405);
});
