import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { expect, it, onTestFinished } from 'vitest';

import { ModelSettingsStore } from './settings.js';
import { privateWriter } from './writer.js';

it('never retries an uncertain commit or switches to a local save on conflict', async () => {
  const home = await mkdtemp(join(tmpdir(), 'cb-save-'));
  const path = join(home, 'model-settings.json');
  const initial = '{ "extension": true }\n';
  await writeFile(path, initial);

  const calls: unknown[] = [];
  const server = createServer(async (request, response) => {
    let bytes = '';
    for await (const chunk of request) bytes += chunk;

    calls.push({ prior: request.headers['x-codeberg-prior'], saved: JSON.parse(bytes) });
    if (calls.length === 1) {
      request.socket.destroy();

      return;
    }

    response.writeHead(409);
    response.end('private failure');
  });
  onTestFinished(async () => {
    server.close();
    await rm(home, { recursive: true, force: true });
  });
  server.listen(join(home, 'm.sock'));
  await once(server, 'listening');

  const selection = { key: 'openai:sample', effort: 'provider-default' } as const;
  const store = new ModelSettingsStore({
    home,
    defaultChat: selection,
    defaultLearning: selection,
    writer: privateWriter(join(home, 'web.sock')),
  });

  const update = { chat: selection, learning: selection, extension: false };
  await expect(store.update(update)).rejects.toMatchObject({ status: 503 });
  expect(calls).toHaveLength(1);
  await expect(store.update(update)).rejects.toMatchObject({ status: 409 });

  const expected = {
    prior: createHash('sha256').update(initial).digest('hex'),
    saved: { ...update, extension: true },
  };
  expect(calls).toEqual([expected, expected]);
  expect(await readFile(path, 'utf8')).toBe(initial);
});
