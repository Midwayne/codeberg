import { mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it } from 'vitest';

import { DreamingReports } from '../core/learning/dreaming/reports.js';
import { LearningStore } from '../core/learning/store.js';
import { dreamingCommand } from './dreaming.js';

const roots: string[] = [];

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

async function project(status: 'proposed' | 'applied') {
  const root = await mkdtemp(join(tmpdir(), 'cli-dreaming-'));
  roots.push(root);
  await writeFile(join(root, 'settings.json'), JSON.stringify({ portable: true }));

  const store = new LearningStore(root, async () => []);
  await new DreamingReports(root).save({
    schema_version: 1,
    id: 'dream-cli',
    created_at: new Date().toISOString(),
    summary: 'Nothing',
    considered: 0,
    omitted: 0,
    changes: [],
    status: 'proposed',
    decisions: [],
  });

  if (status === 'applied') {
    await mkdir(join(root, 'dreaming', 'dream-cli'), { recursive: true });
    await writeFile(
      join(root, 'dreaming', 'dream-cli', '00000001.json'),
      JSON.stringify({
        status: 'applied',
        decisions: [{ action: 'apply', timestamp: new Date().toISOString() }],
      }),
    );
  }

  return store;
}

it('saves a decision without touching the job queue, which only the running app changes', async () => {
  const store = await project('applied');

  await expect(dreamingCommand('dream-undo', ['dream-cli'], store)).resolves.toMatchObject({
    status: 'undone',
  });

  for (const status of ['pending', 'processing', 'completed', 'failed'])
    expect(await readdir(join(store.root, 'jobs', status)).catch(() => [])).toEqual([]);
});
