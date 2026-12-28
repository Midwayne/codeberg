// Observe only the demo grep in an isolated project. Never log arguments.
import { appendFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const gate = join(home, 'hold-demo-tool');
const endpoint = process.env.CODEBERG_DAEMON_URL + '/projects/p-0000000000000001/tools/call';
const fetch = globalThis.fetch;

globalThis.fetch = async (input, init) => {
  if (String(input) === endpoint && JSON.parse(init.body).name === 'grep') {
    appendFileSync(join(home, 'demo-tools'), 'grep\n');

    for (let attempt = 0; existsSync(gate); attempt++) {
      if (attempt === 500) throw new Error('demo tool hold timed out');

      await sleep(10);
    }
  }

  return fetch(input, init);
};
