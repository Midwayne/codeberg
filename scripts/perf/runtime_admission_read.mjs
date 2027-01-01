// Hold only the first synthetic admission until both readers reach Node.
import { existsSync, writeFileSync } from 'node:fs';
import fs from 'node:fs/promises';
import { Server } from 'node:http';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const hold = join(home, 'hold-checkpoint');
const sessions = join(home, 'projects', 'p-0000000000000001', 'web-sessions');
const prefix = join(sessions, '.runs', 'race') + '/';
const { rename } = fs;
const { emit } = Server.prototype;

Server.prototype.emit = function (event, ...args) {
  const result = emit.call(this, event, ...args);

  if (event === 'request' && existsSync(hold)) {
    const path = args[0].url.split('?')[0];

    for (const action of ['run', 'stream', 'stop']) {
      if (path === '/api/chat/race/' + action) writeFileSync(join(home, action + '-arrived'), '');
    }
  }

  return result;
};

fs.rename = async (from, to) => {
  if (String(to).startsWith(prefix) && String(to).endsWith('/run.json') && existsSync(hold)) {
    writeFileSync(join(home, 'saving-checkpoint'), '');

    for (let attempt = 0; existsSync(hold); attempt++) {
      if (attempt === 800) throw new Error('admission hold timed out');
      await sleep(10);
    }

    if (existsSync(join(home, 'fail-checkpoint'))) throw new Error('fixture save failed');
  }

  await rename(from, to);
};

syncBuiltinESMExports();
