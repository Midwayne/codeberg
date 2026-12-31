import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';

import { expect, it, vi } from 'vitest';

import { UpdateControl } from './control.js';

const idle = { state: 'idle', current: 'fixture', automatic: false };

it('rejects a redirect without dispatching the update request twice', async () => {
  const paths: string[] = [];
  const server = createServer((request, response) => {
    paths.push(request.url!);

    if (request.url === '/check') {
      response.writeHead(307, { Location: '/other' });
      response.end();
      return;
    }

    response.end(JSON.stringify(idle));
  });

  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));

  try {
    const { port } = server.address() as AddressInfo;
    const env = { CODEBERG_UPDATE_CONTROL_URL: `http://127.0.0.1:${port}` };

    await expect(new UpdateControl({ env }).check()).rejects.toMatchObject({ status: 503 });
    expect(paths).toEqual(['/check']);
  } finally {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
  }
});

it('accepts exactly 64 KiB and rejects a larger status even with multibyte text', async () => {
  const env = { CODEBERG_UPDATE_CONTROL_URL: 'http://127.0.0.1:1' };
  const status = { ...idle, message: 'á'.repeat(100) };
  const json = JSON.stringify(status);
  const body = json + ' '.repeat(65536 - Buffer.byteLength(json));
  const fetch = vi.fn<typeof globalThis.fetch>()
    .mockResolvedValueOnce(new Response(body))
    .mockResolvedValueOnce(new Response(body + ' '));

  const client = new UpdateControl({ env, fetch });

  await expect(client.status()).resolves.toEqual(status);
  await expect(client.status()).rejects.toMatchObject({ status: 503 });
});

it('rejects oversized refusal bodies before trimming them to a short reason', async () => {
  const env = { CODEBERG_UPDATE_CONTROL_URL: 'http://127.0.0.1:1' };
  const body = ' '.repeat(65536) + 'changed';
  const fetch = vi.fn<typeof globalThis.fetch>().mockResolvedValue(new Response(body, { status: 409 }));

  await expect(new UpdateControl({ env, fetch }).restart()).rejects.toMatchObject({ status: 503 });
});

it('rejects malformed UTF-8 inside an otherwise valid status message', async () => {
  const env = { CODEBERG_UPDATE_CONTROL_URL: 'http://127.0.0.1:1' };
  const json = Buffer.from(JSON.stringify({ ...idle, message: '!' }));
  json[json.indexOf('!')] = 255;

  const fetch = vi.fn<typeof globalThis.fetch>().mockResolvedValue(new Response(json));

  await expect(new UpdateControl({ env, fetch }).status()).rejects.toMatchObject({ status: 503 });
});
