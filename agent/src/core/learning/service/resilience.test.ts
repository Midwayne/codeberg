import { access, mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it, vi } from 'vitest';

import { withFileLock } from '../../fs-lock.js';
import { isDailyDreaming } from '../dreaming/scheduler.js';
import { LearningService } from '../service.js';
import { SETTINGS_RESET_MESSAGE } from './problems.js';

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
  expect(learning.problems()).toEqual([SETTINGS_RESET_MESSAGE]);

  await learning.updateSettings({ enabled: true });
  expect((await readdir(root)).some((file) => file.startsWith('settings.json.corrupt-'))).toBe(
    true,
  );
  expect(learning.problems()).toEqual([]);
});

it('still schedules consolidation when the source refresh scan fails at startup', async () => {
  const { learning } = await service({ generator: { generate: async () => '{"action":"none"}' } });
  await learning.updateSettings({ dreaming: true });
  vi.spyOn(learning.store, 'knowledgeArtifacts').mockRejectedValue(new Error('disk read failed'));

  await learning.initialize();

  const pending = await learning.queue.list('pending');
  expect(pending.some((job) => isDailyDreaming(job.interaction_id))).toBe(true);
  expect(learning.problems().join('\n')).toContain(
    'Checking saved knowledge against the code failed: Error: disk read failed',
  );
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

it("saves settings without stalling on another process's pack lock, then withdraws what it wrote", async () => {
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
  expect(Date.now() - started).toBeLessThan(2_500);

  // The other process publishes while it still holds the lock, then releases it.
  await writeFile(learning.portable.files.markdownPath, '# stale');
  release();
  await held;

  await vi.waitFor(() => expect(access(learning.portable.files.markdownPath)).rejects.toThrow(), {
    timeout: 3_000,
  });
});

it('keeps a saved decision when the follow-up pack update fails', async () => {
  const { learning } = await service();
  await learning.initialize();
  await learning.updateSettings({ portable: true });
  const report = await learning.dreamingReports.save({
    schema_version: 1,
    id: 'dream-saved',
    created_at: new Date().toISOString(),
    summary: 'Nothing',
    considered: 0,
    omitted: 0,
    changes: [],
    status: 'proposed',
    decisions: [],
  });
  const applied = {
    status: 'applied',
    decisions: [{ action: 'apply', timestamp: new Date().toISOString() }],
  };
  await mkdir(join(learning.store.root, 'dreaming', report.id), { recursive: true });
  await writeFile(
    join(learning.store.root, 'dreaming', report.id, '00000001.json'),
    JSON.stringify(applied),
  );
  vi.spyOn(learning.queue, 'enqueuePortableSync').mockRejectedValue(new Error('disk full'));

  await expect(learning.decideDreaming(report.id, 'undo')).resolves.toMatchObject({
    status: 'undone',
  });
});
