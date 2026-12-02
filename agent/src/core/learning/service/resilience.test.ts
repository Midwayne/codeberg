import { mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it, vi } from 'vitest';

import { withFileLock } from '../../fs-lock.js';
import { isDailyDreaming } from '../dreaming/scheduler.js';
import { LearningService } from '../service.js';

const roots: string[] = [];
const services: LearningService[] = [];

afterEach(async () => {
  for (const service of services.splice(0)) {
    service.stop();
    await service.waitForCurrent();
  }

  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

async function service(options: ConstructorParameters<typeof LearningService>[0] = {}) {
  const root = await mkdtemp(join(tmpdir(), 'learning-resilience-'));
  roots.push(root);

  const learning = new LearningService({ root, ...options });
  services.push(learning);

  return { learning, root };
}

it('reads corrupt notes as none and keeps the file aside before saving new ones', async () => {
  const { learning, root } = await service();
  await mkdir(join(root, 'profile'), { recursive: true });
  await writeFile(join(root, 'profile', 'notes.json'), '{"truncated');

  expect(await learning.profile.list()).toEqual([]);

  await learning.profile.update(() => [
    {
      id: 'profile-a',
      kind: 'preference',
      statement: 'Short answers.',
      evidence: 'short',
      source_interactions: [],
      created_at: 'd',
      updated_at: 'd',
    },
  ]);

  expect(await learning.profile.list()).toHaveLength(1);
  expect(
    (await readdir(join(root, 'profile'))).some((file) => file.startsWith('notes.json.corrupt-')),
  ).toBe(true);
});

it('pauses learning when its settings file is corrupt instead of re-enabling defaults', async () => {
  const { learning, root } = await service();
  await writeFile(join(root, 'settings.json'), '{"truncated');

  expect((await learning.getSettings()).enabled).toBe(false);

  await learning.updateSettings({ enabled: true });
  expect((await readdir(root)).some((file) => file.startsWith('settings.json.corrupt-'))).toBe(
    true,
  );
});

it('still schedules consolidation when the source refresh scan fails at startup', async () => {
  const { learning } = await service({ generator: { generate: async () => '{"action":"none"}' } });
  await learning.updateSettings({ dreaming: true });
  vi.spyOn(learning.store, 'knowledgeArtifacts').mockRejectedValue(new Error('disk read failed'));

  await learning.initialize();

  const pending = await learning.queue.list('pending');
  expect(pending.some((job) => isDailyDreaming(job.interaction_id))).toBe(true);
});

it('lets only one of two simultaneous cleanups run while portable work is running', async () => {
  const { learning } = await service();
  await learning.initialize();
  vi.spyOn(learning.worker!, 'isRunning').mockReturnValue(true);

  let finish!: () => void;
  const slow = () => new Promise<void>((resolve) => (finish = resolve));

  const results = Promise.allSettled([
    learning.withMaintenance(slow),
    learning.withMaintenance(slow),
  ]);
  await vi.waitFor(() => expect(finish).toBeDefined());
  finish();

  const [first, second] = await results;
  expect(first.status).toBe('fulfilled');
  expect(second).toMatchObject({ status: 'rejected', reason: new Error('learning is busy') });
});

it('saves settings without waiting for the pack lock when no pack is published', async () => {
  const { learning, root } = await service();
  await mkdir(join(root, 'portable'), { recursive: true });

  let release!: () => void;
  const held = withFileLock(
    join(root, 'portable', '.pack-lock'),
    { timeoutMs: 0, intervalMs: 0, staleMs: 60_000, busy: () => new Error('busy') },
    () => new Promise<void>((resolve) => (release = resolve)),
  );

  const started = Date.now();
  await learning.updateSettings({ profile: false });
  expect(Date.now() - started).toBeLessThan(1_000);

  release();
  await held;
});
