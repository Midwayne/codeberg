// Stop only the disposable demo agent. Keep the real append, sync and rename calls.
import './runtime_admission.mjs';
import { readFileSync, writeFileSync } from 'node:fs';
import fs from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { dirname, join } from 'node:path';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const point = readFileSync(join(home, 'exit-at'), 'utf8');
const store = join(home, 'projects', 'p-0000000000000001', 'web-sessions');
const runs = join(store, '.runs', 'race');
const snapshot = join(store, 'race.json');
const marker = join(store, '.meta', 'race.json');
let terminal = false;
const { open, rename } = fs;

function matches(path, name) {
  return typeof path === 'string' && dirname(dirname(path)) === runs && path.endsWith('/' + name);
}

function exitAt(boundary) {
  if (point !== boundary) return;

  writeFileSync(join(home, 'exited'), boundary);
  process.exit(0);
}

function watchCompletion(file) {
  const write = file.writeFile.bind(file);
  const sync = file.sync.bind(file);
  let completed = false;

  file.writeFile = async (data, ...args) => {
    for (const line of String(data).trimEnd().split('\n')) {
      const event = JSON.parse(line);
      if (event.kind === 'tool' && event.state === 'completed') {
        exitAt('before-result');
        completed = true;
      }
    }
    await write(data, ...args);
  };

  file.sync = async () => {
    if (completed) exitAt('before-sync');
    await sync();
    if (completed) exitAt('after-sync');
  };
}

fs.open = async (path, ...args) => {
  const file = await open(path, ...args);
  if (matches(path, 'events.jsonl') && args[0] === 'a') watchCompletion(file);

  return file;
};

fs.rename = async (from, to) => {
  if (terminal && to === snapshot) exitAt('snapshot-before');

  await rename(from, to);

  if (terminal && to === snapshot) exitAt('snapshot-after');
  if (terminal && to === marker) exitAt('snapshot-marked');

  if (matches(to, 'run.json') && JSON.parse(readFileSync(to, 'utf8')).status === 'completed') {
    terminal = true;
    exitAt('checkpoint');
  }
};

syncBuiltinESMExports();
