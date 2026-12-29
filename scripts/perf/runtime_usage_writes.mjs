// Stall a synthetic append and fail exactly one subsequent open.
import { existsSync, writeFileSync } from 'node:fs';
import fs from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { dirname, join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const gate = join(home, 'hold-usage');
const { open } = fs;
let appends = 0;

fs.open = async (path, flags, ...args) => {
  if (typeof path === 'string' && dirname(path) === join(home, 'usage') && flags === 'a+') {
    appends++;

    if (appends === 1) {
      writeFileSync(join(home, 'waiting'), '');
      for (let attempt = 0; existsSync(gate); attempt++) {
        if (attempt === 500) throw new Error('timed out holding usage append');
        await sleep(10);
      }
    } else if (appends === 2) {
      throw Object.assign(new Error('simulated ledger full'), { code: 'ENOSPC' });
    }
  }

  return open(path, flags, ...args);
};

syncBuiltinESMExports();
