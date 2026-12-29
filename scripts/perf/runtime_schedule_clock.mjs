import { appendFileSync, readFileSync } from 'node:fs';
import fs from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const offset = join(home, 'offset');
const now = Date.now;

// Only the disposable agent observes the jump. Timer intervals remain real.
Date.now = () => now() + Number(readFileSync(offset, 'utf8'));

const { readFile } = fs;

fs.readFile = async (path, ...args) => {
  if (String(path).endsWith('/.schedules/queue.json')) appendFileSync(join(home, 'ticks'), '.');
  return readFile(path, ...args);
};

syncBuiltinESMExports();
