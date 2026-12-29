// Delay only the known demo file read. Resolve it only by cancelling the request.
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { home, pendingRead } from './runtime_pending.mjs';

const endpoint = process.env.CODEBERG_DAEMON_URL + '/projects/p-0000000000000001/tools/call';
const fetch = globalThis.fetch;

globalThis.fetch = async (input, init) => {
  if (String(input) === endpoint && existsSync(join(home, 'hold-source'))) {
    const { name, args } = JSON.parse(init.body);
    if (name === 'read_file' && args.path === 'lib.rs') {
      await pendingRead(init.signal);
    }
  }

  return fetch(input, init);
};
