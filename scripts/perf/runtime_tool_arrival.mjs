// Observe a browser inspection arriving in Node, before either settings queue.
import { subscribe } from 'node:diagnostics_channel';
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { home } from './runtime_pending.mjs';

const hold = join(home, 'hold-disable');

subscribe('http.server.request.start', ({ request }) => {
  if (request.url === '/api/settings/tools' && request.method === 'GET' && existsSync(hold)) {
    writeFileSync(join(home, 'inspect-arrived'), '');
  }
});
