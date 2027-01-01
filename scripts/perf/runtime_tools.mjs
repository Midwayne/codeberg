// Record control operations only. Never install or start a real search service.
import { appendFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';

import { home, pendingRead } from './runtime_pending.mjs';

const endpoint = process.env.CODEBERG_SEARCH_CONTROL_URL;
const log = join(home, 'search-operations');
const fetch = globalThis.fetch;
let enabled = false;

globalThis.fetch = async (input, options) => {
  if (String(input) !== endpoint) return fetch(input, options);

  const method = options?.method ?? 'GET';
  if (method === 'PUT') enabled = JSON.parse(options.body).enabled;
  appendFileSync(log, JSON.stringify([method, enabled]) + '\n');

  if (method === 'GET' && existsSync(join(home, 'hold-tools'))) {
    await pendingRead(options.signal);
  }

  return Response.json(enabled
    ? { status: 'ready', url: 'http://127.0.0.1:1' }
    : { status: 'disabled' });
};
