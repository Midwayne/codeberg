// Record only attempts to read a known fixture checkpoint during initialization.
import { appendFileSync } from 'node:fs';
import fs from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const store = join(home, 'projects', 'p-0000000000000001', 'web-sessions');
const checkpoint = join(store, '.runs', 'seed', 'run', 'run.json');
const { readFile } = fs;

fs.readFile = async (path, ...args) => {
  if (path === checkpoint) appendFileSync(join(home, 'opened'), 'seed run\n');

  return readFile(path, ...args);
};

syncBuiltinESMExports();
