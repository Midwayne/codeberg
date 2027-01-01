// Interrupt the disposable agent only after the real atomic publication.
import { readFileSync, writeFileSync } from 'node:fs';
import fs from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { dirname, join } from 'node:path';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const point = readFileSync(join(home, 'exit-at'), 'utf8');
const store = join(home, 'projects', 'p-0000000000000001', 'web-sessions');
const queue = join(store, '.schedules', 'queue.json');
const runs = join(store, '.runs', 'seed');
const { rename } = fs;

function stop() {
  writeFileSync(join(home, 'exited'), point);
  process.exit(0);
}

fs.rename = async (from, to) => {
  await rename(from, to);

  if (point === 'reserved' && to === queue) {
    const [job] = JSON.parse(readFileSync(to, 'utf8'));
    if (job.status === 'running' && !job.lastRunId) stop();
  }

  if (dirname(dirname(to)) !== runs || !to.endsWith('/run.json')) return;

  const run = JSON.parse(readFileSync(to, 'utf8'));
  if (run.requestId === 'scheduled-0' && run.status === point) stop();
};

syncBuiltinESMExports();
