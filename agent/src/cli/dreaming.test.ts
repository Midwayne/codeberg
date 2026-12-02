import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it, vi } from 'vitest';

import { DreamingReports } from '../core/learning/dreaming/reports.js';
import { PortableMemory } from '../core/learning/portable/memory.js';
import { LearningStore } from '../core/learning/store.js';
import { dreamingCommand } from './dreaming.js';

const roots: string[] = [];

afterEach(async () => {
  vi.restoreAllMocks();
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

it('reports a saved decision as saved even when the memory pack update fails', async () => {
  const store = await project('applied');
  vi.spyOn(PortableMemory.prototype, 'sync').mockRejectedValue(new Error('pack lock busy'));
  vi.spyOn(console, 'error').mockImplementation(() => undefined);

  await expect(dreamingCommand('dream-undo', ['dream-cli'], store)).resolves.toMatchObject({
    status: 'undone',
  });
});

it('does not update the memory pack after a dismiss, matching the app', async () => {
  const store = await project('proposed');
  const sync = vi.spyOn(PortableMemory.prototype, 'sync');

  await dreamingCommand('dream-dismiss', ['dream-cli'], store);

  expect(sync).not.toHaveBeenCalled();
});
