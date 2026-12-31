// Pause a simulated disable between the preference write and worker response.
import './runtime_tools.mjs';
import { subscribe } from 'node:diagnostics_channel';
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

import { home } from './runtime_pending.mjs';

const endpoint = process.env.CODEBERG_SEARCH_CONTROL_URL;
const fetch = globalThis.fetch;
const hold = join(home, 'hold-disable');

subscribe('http.server.request.start', ({ request }) => {
  if (request.url === '/api/settings/tools' && request.method === 'GET' && existsSync(hold)) {
    writeFileSync(join(home, 'inspect-arrived'), '');
  }
});

globalThis.fetch = async (input, options) => {
  if (String(input) === endpoint && options.method === 'PUT' && existsSync(hold)) {
    writeFileSync(join(home, 'disabling'), '');

    while (existsSync(hold)) await sleep(10, undefined, { signal: options.signal });
  }

  const response = await fetch(input, options);

  if (String(input) === endpoint) {
    writeFileSync(join(home, 'last-worker'), await response.clone().text());
  }

  return response;
};
