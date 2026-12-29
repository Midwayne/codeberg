// Hold just the selected project's document until the client disconnects.
import fs from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';
import { home, pendingRead } from './runtime_pending.mjs';

const target = join(home, 'projects', 'p-0000000000000001', 'skills', 'local', 'SKILL.md');
const read = fs.readFile;

fs.readFile = async (path, options) => {
  if (path === target && existsSync(join(home, 'hold-skill'))) {
    await pendingRead(options?.signal);
  }

  return read(path, options);
};

syncBuiltinESMExports();
