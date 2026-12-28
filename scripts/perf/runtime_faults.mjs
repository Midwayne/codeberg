// Loaded only in the disposable fault replay. Match one fixture path exactly.
import fs from 'node:fs/promises';
import { appendFileSync, existsSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const seed = join(home, 'projects', 'p-0000000000000001', 'web-sessions', 'seed.json');

function active(name) {
  if (!existsSync(join(home, name))) return false;

  appendFileSync(join(home, 'observations'), name + '\n');
  return true;
}

const { open, readFile, unlink } = fs;

fs.unlink = async (path) => {
  if (path === seed && active('delete-denied')) {
    throw Object.assign(new Error('Chat removal denied'), { code: 'EACCES' });
  }

  return unlink(path);
};

fs.open = async (path, ...args) => {
  if (String(path).startsWith(seed + '.') && active('disk-full')) {
    throw Object.assign(new Error('No space left on device'), { code: 'ENOSPC' });
  }

  return open(path, ...args);
};

fs.readFile = async (path, ...args) => {
  if (path === seed && active('slow-read')) await sleep(150);

  return readFile(path, ...args);
};
syncBuiltinESMExports();

const fetch = globalThis.fetch;
globalThis.fetch = async (input, init) => {
  if (String(input) === process.env.CODEBERG_DAEMON_URL + '/projects' && active('slow-catalog')) {
    await sleep(1800, undefined, { signal: init.signal });
  }

  return fetch(input, init);
};
