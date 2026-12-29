// Delay only the known demo file read. Resolve it only by cancelling the request.
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const endpoint = process.env.CODEBERG_DAEMON_URL + '/projects/p-0000000000000001/tools/call';
const fetch = globalThis.fetch;

globalThis.fetch = async (input, init) => {
  if (String(input) === endpoint && existsSync(join(home, 'hold-source'))) {
    const { name, args } = JSON.parse(init.body);
    if (name === 'read_file' && args.path === 'lib.rs') {
      writeFileSync(join(home, 'reading'), '');

      try {
        await sleep(20_000, undefined, { signal: init.signal });
      } catch (error) {
        if (init.signal.aborted) writeFileSync(join(home, 'cancelled'), '');
        throw error;
      }
    }
  }

  return fetch(input, init);
};
