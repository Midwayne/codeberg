// Trace only synthetic project IDs and operation names, never queue contents.
import fs from 'node:fs';
import promises from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { join, relative } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const gate = join(home, 'hold-probes');
const { access } = fs;
const { readdir } = promises;

function identify(path) {
  if (typeof path !== 'string') return;

  const name = relative(join(home, 'projects'), path);
  return /^(p-[a-f0-9]{16})\/web-sessions\/(\.jobs|\.schedules\/queue\.json)$/.exec(name);
}

function record(event, id, kind) {
  fs.appendFileSync(join(home, 'probes'), [event, id, kind].join(' ') + '\n');
}

fs.access = (path, ...args) => {
  const match = identify(path);
  if (!match) return access(path, ...args);

  const [, id, target] = match;
  const kind = target === '.jobs' ? 'jobs' : 'queue';
  const callback = args.pop();
  record('start', id, kind);

  return access(path, ...args, async (error) => {
    for (let attempt = 0; fs.existsSync(gate) && attempt < 1500; attempt++) {
      await sleep(10);
    }

    if (error && error.code !== 'ENOENT') record('error', id, error.code);
    record('end', id, kind);
    callback(error);
  });
};

promises.readdir = async (path, ...args) => {
  const match = identify(path);
  if (match?.[2] === '.jobs') record('restore', match[1], 'jobs');

  return readdir(path, ...args);
};

syncBuiltinESMExports();
