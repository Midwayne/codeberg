import './runtime_admission.mjs';
// Hold each demo agent after publishing its reservation, before admission.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import fs from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const home = process.env.CODEBERG_HOME ?? process.env.HOME;
const queue = join(home, 'projects', 'p-0000000000000001', 'web-sessions', '.schedules', 'queue.json');
const gate = join(home, 'hold-reservation');
const { rename } = fs;

fs.rename = async (from, to) => {
  await rename(from, to);
  if (to !== queue || !existsSync(gate)) return;

  const [job] = JSON.parse(readFileSync(queue, 'utf8'));
  if (job.status !== 'running' || job.lastRunId) return;

  writeFileSync(join(home, 'reserved-' + process.pid), '');
  for (let attempt = 0; existsSync(gate); attempt++) {
    if (attempt === 1500) throw new Error('reservation hold timed out');
    await sleep(10);
  }
};

syncBuiltinESMExports();
