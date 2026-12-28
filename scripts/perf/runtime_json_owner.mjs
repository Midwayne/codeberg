// Hold one fixture publication before its atomic rename. Never inspect the payload.
import { appendFileSync, existsSync } from 'node:fs';
import fs from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const store = join(home, 'projects', 'p-0000000000000001', 'web-sessions');
const seed = join(store, 'seed.json');
const inactive = join(store, 'old.json');
const hold = join(home, 'hold-publication');
const { rename, unlink } = fs;

function observe(event) {
  appendFileSync(join(home, 'writer.log'), `${process.pid} ${event}\n`);
}

fs.rename = async (from, to) => {
  if (to === seed && existsSync(hold)) {
    observe('waiting');

    for (let attempt = 0; existsSync(hold); attempt++) {
      if (attempt === 500) throw new Error('fixture publication timed out');

      await sleep(10);
    }
  }

  await rename(from, to);
  if (to === seed) observe('published');
};

fs.unlink = async (path) => {
  await unlink(path);
  if (path === seed) observe('deleted');
  if (path === inactive) observe('cleaned');
};

syncBuiltinESMExports();
