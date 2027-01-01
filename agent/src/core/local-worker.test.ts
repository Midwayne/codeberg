import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it } from 'vitest';

import { LocalWorker } from './local-worker.js';

it('shares a failed capability probe and verifies the repaired binary on the next request', async () => {
  const root = await mkdtemp(join(tmpdir(), 'codeberg-worker-'));
  const binary = join(root, 'worker');
  const probes = join(root, 'probes');
  const first = new LocalWorker(root, binary);
  const second = new LocalWorker(root, binary);

  try {
    await writeFile(binary, `#!/usr/bin/env node
const fs = require('node:fs');
if (process.argv[2] === '--capabilities') {
  fs.appendFileSync(__dirname + '/probes', 'x');
  if (!fs.existsSync(__dirname + '/healthy')) process.exit(1);
  console.log(JSON.stringify({ agent_worker: 1 }));
} else {
  require('node:readline').createInterface({ input: process.stdin }).on('line', (line) => {
    console.log(JSON.stringify({ value: JSON.parse(line).id }));
  });
}
`, { mode: 0o700 });

    const failed = await Promise.allSettled([first.request({ id: 1 }), second.request({ id: 2 })]);
    expect(failed.map((result) => result.status)).toEqual(['rejected', 'rejected']);
    expect(await readFile(probes, 'utf8')).toBe('x');

    await writeFile(join(root, 'healthy'), '');
    await expect(first.request({ id: 3 })).resolves.toBe(3);
    await expect(second.request({ id: 4 })).resolves.toBe(4);
    expect(await readFile(probes, 'utf8')).toBe('xx');
  } finally {
    first.cancel();
    second.cancel();
    await rm(root, { recursive: true, force: true });
  }
});

it.each([
  ['invalid JSON', 'echo private-output'],
  ['failed command', 'echo private-output >&2; exit 1'],
  ['older daemon', 'echo \'{"agent_worker":0}\''],
])('reports an actionable worker error for %s without disclosing probe output', async (_, probe) => {
  const root = await mkdtemp(join(tmpdir(), 'codeberg-probe-'));
  const binary = join(root, 'worker');
  const worker = new LocalWorker(root, binary);

  try {
    await writeFile(binary, `#!/bin/sh\n${probe}\n`, { mode: 0o700 });

    const error = await worker.request({ op: 'list' }).catch((reason: Error) => reason);

    expect(error).toBeInstanceOf(Error);
    expect(String(error)).toMatch(/update.*codeberg-d/i);
    expect(String(error)).not.toContain('private-output');
  } finally {
    worker.cancel();
    await rm(root, { recursive: true, force: true });
  }
});
