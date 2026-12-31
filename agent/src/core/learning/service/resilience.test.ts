import { access, mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it, vi } from 'vitest';

import { isDailyDreaming } from '../dreaming/scheduler.js';
import { LearningService } from '../service.js';
import { portableSyncJobId } from '../portable/jobs.js';
import { schedulePortableSync } from './portable.js';
import { SETTINGS_RESET_MESSAGE } from './problems.js';
import type { LearningServiceState } from './state.js';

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
  expect(failingSteps(learning)).toContain('refresh_scan_failed');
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

it('withdraws the pack at once when sharing is turned off during a slow build', async () => {
  const { learning } = await service({ packWriter: true });
  await learning.updateSettings({ portable: true });

  let finishScan!: () => void;
  vi.spyOn(learning.store, 'currentKnowledgeArtifacts').mockImplementation(
    () => new Promise((resolve) => (finishScan = () => resolve([]))),
  );
  const building = learning.portable.build();
  await vi.waitFor(() => expect(finishScan).toBeDefined());

  const started = Date.now();
  await learning.updateSettings({ portable: false });
  expect(Date.now() - started).toBeLessThan(500);

  finishScan();
  await building;
  await expect(access(learning.portable.files.markdownPath)).rejects.toThrow();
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

it('clears a watcher failure as soon as a later watcher update works, with honest retry wording', async () => {
  const { learning } = await service({ generator: { generate: async () => '{"action":"none"}' } });
  const watcher = (learning as unknown as { state: LearningServiceState }).state.sourceWatcher;
  // Both startup updates fail: the one inside the source scan and the one after it.
  vi.spyOn(watcher, 'sync')
    .mockRejectedValueOnce(new Error('repository unreadable'))
    .mockRejectedValueOnce(new Error('repository unreadable'));

  await learning.initialize();
  expect(failingSteps(learning)).toContain('watcher_update_failed');

  await learning.updateSettings({ profile: false });
  expect(failingSteps(learning)).not.toContain('watcher_update_failed');
});

it('updates the memory pack after a consolidation decision made in another process', async () => {
  const { learning, root } = await service({ packWriter: true });
  await learning.initialize();
  await learning.updateSettings({ portable: true });
  await learning.waitForCurrent();
  const state = (learning as unknown as { state: LearningServiceState }).state;
  await schedulePortableSync(state);
  learning.worker!.pause();

  await mkdir(join(root, 'dreaming'), { recursive: true });
  await writeFile(join(root, 'dreaming', '.revision'), `${Date.now()}\n`);
  await new Promise((resolve) => setTimeout(resolve, 1_100));
  await schedulePortableSync(state);

  expect((await learning.queue.get(portableSyncJobId()))?.status).toBe('pending');
});

it('clears a watcher failure once watching is turned off', async () => {
  const { learning } = await service({ generator: { generate: async () => '{"action":"none"}' } });
  const watcher = (learning as unknown as { state: LearningServiceState }).state.sourceWatcher;
  vi.spyOn(watcher, 'sync').mockRejectedValue(new Error('repository unreadable'));

  await learning.initialize();
  expect(failingSteps(learning)).toContain('watcher_update_failed');

  await learning.updateSettings({ knowledgeRefresh: false });
  expect(failingSteps(learning)).not.toContain('watcher_update_failed');
});

it('keeps known settings when a newer build added keys this one does not know', async () => {
  const { learning, root } = await service();
  await writeFile(
    join(root, 'settings.json'),
    JSON.stringify({ profile: false, futureSwitch: true }),
  );

  expect(await learning.getSettings()).toMatchObject({ enabled: true, profile: false });
  expect(learning.problems()).toEqual([]);
});

it('pauses learning on settings that are not an object or have a wrong-typed switch', async () => {
  for (const content of [
    'null',
    JSON.stringify({ enabled: 'false' }),
    JSON.stringify({ categories: [] }),
  ]) {
    const { learning, root } = await service();
    await writeFile(join(root, 'settings.json'), content);

    expect((await learning.getSettings()).enabled).toBe(false);
    expect(learning.problems()).toEqual([SETTINGS_RESET_MESSAGE]);
  }
});

it('updates the memory pack after cleanup even when the watcher update fails', async () => {
  const { learning } = await service({
    packWriter: true,
    generator: { generate: async () => '{"action":"none"}' },
  });
  await learning.initialize();
  await learning.updateSettings({ portable: true });
  await learning.waitForCurrent();
  learning.worker!.pause();

  const watcher = (learning as unknown as { state: LearningServiceState }).state.sourceWatcher;
  vi.spyOn(watcher, 'sync').mockRejectedValue(new Error('repository unreadable'));
  const sync = vi.spyOn(learning.queue, 'enqueuePortableSync');

  await learning.withMaintenance(async () => undefined);

  expect(sync).toHaveBeenCalled();
});

/** The background steps currently failing, by name. */
function failingSteps(learning: LearningService): string[] {
  return [...(learning as unknown as { state: LearningServiceState }).state.problems.keys()];
}

it('still requests a pack update after a settings change when the source refresh fails', async () => {
  const { learning } = await service({
    packWriter: true,
    generator: { generate: async () => '{"action":"none"}' },
  });
  await learning.initialize();
  learning.worker!.pause();
  vi.spyOn(learning.store, 'knowledgeArtifacts').mockRejectedValue(new Error('disk read failed'));
  const sync = vi.spyOn(learning.queue, 'enqueuePortableSync');

  await learning.updateSettings({ portable: true });

  expect(sync).toHaveBeenCalled();
});

it('reconciles watches without resolving repository versions on an empty Knowledge scan', async () => {
  const repositories = vi.fn(async () => []);
  const { learning } = await service({
    generator: { generate: async () => '' },
    repositories,
  });

  const { sourceWatcher } = (learning as unknown as { state: LearningServiceState }).state;
  const sync = vi.spyOn(sourceWatcher, 'sync');

  await learning.refreshKnowledge();

  expect(sync).toHaveBeenCalledOnce();
  expect(repositories).not.toHaveBeenCalled();
});
