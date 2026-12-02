import { access, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it, vi } from 'vitest';

import { portableSyncJobId } from '../portable/jobs.js';
import { PORTABLE_SYNC_INTERVAL_MS, schedulePortableSync } from './portable.js';
import { LearningService } from '../service.js';
import { LearningServiceState } from './state.js';

const roots: string[] = [];

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

it('removes the pack files when sharing is turned off and keeps them while it is on', async () => {
  const root = await mkdtemp(join(tmpdir(), 'portable-withdraw-'));
  roots.push(root);
  const service = new LearningService({ root, packWriter: true });
  await service.initialize();

  await service.updateSettings({ portable: true });
  await service.portable.build();
  await service.updateSettings({ portableNotes: true });
  await expect(access(service.portable.files.markdownPath)).resolves.toBeUndefined();

  await service.updateSettings({ portable: false });
  await expect(access(service.portable.files.markdownPath)).rejects.toThrow();
  await expect(access(service.portable.files.jsonPath)).rejects.toThrow();

  service.stop();
  await service.waitForCurrent();
});

it('schedules a catch-up sync only when opted in and the last one is older than the interval', async () => {
  const root = await mkdtemp(join(tmpdir(), 'portable-schedule-'));
  roots.push(root);
  const state = new LearningServiceState({ root, packWriter: true });
  const status = async () => (await state.queue.get(portableSyncJobId()))?.status;

  await schedulePortableSync(state);
  expect(await status()).toBeUndefined();

  state.preferences.portable = true;
  await schedulePortableSync(state);
  expect(await status()).toBe('pending');

  await state.queue.complete((await state.queue.claim('sync_portable'))!);
  const finished = Date.now();

  await schedulePortableSync(state, new Date(finished + 60_000));
  expect(await status()).toBe('completed');

  await schedulePortableSync(state, new Date(finished + PORTABLE_SYNC_INTERVAL_MS + 60_000));
  expect(await status()).toBe('pending');
});

it('withdraws the pack before startup and when learning is paused', async () => {
  const root = await mkdtemp(join(tmpdir(), 'portable-paused-'));
  roots.push(root);
  const service = new LearningService({ root, packWriter: true });
  const published = () => access(service.portable.files.markdownPath);

  await service.updateSettings({ portable: true });
  await service.portable.build();
  await expect(published()).resolves.toBeUndefined();

  await service.updateSettings({ enabled: false });
  await expect(published()).rejects.toThrow();
});

it('republishes the pack when a shared note is removed', async () => {
  const root = await mkdtemp(join(tmpdir(), 'portable-notes-'));
  roots.push(root);
  const service = new LearningService({ root, packWriter: true });
  await service.initialize();
  await service.updateSettings({ portable: true, portableNotes: true });

  await service.profile.update(() => [
    {
      id: 'profile-usd',
      kind: 'convention',
      statement: 'Amounts are in USD.',
      evidence: 'amounts are in USD',
      source_interactions: [],
      created_at: '2026-01-01',
      updated_at: '2026-01-01',
    },
  ]);
  const pack = () => readFile(service.portable.files.markdownPath, 'utf8').catch(() => '');
  await vi.waitFor(async () => expect(await pack()).toContain('Amounts are in USD.'));

  await service.profile.remove('profile-usd');
  await vi.waitFor(async () => expect(await pack()).not.toContain('Amounts are in USD.'));

  service.stop();
  await service.waitForCurrent();
});

it('lets cleanup run while portable work is queued, then refreshes the pack', async () => {
  const root = await mkdtemp(join(tmpdir(), 'portable-maintenance-'));
  roots.push(root);
  const service = new LearningService({ root, packWriter: true });
  await service.initialize();
  await service.updateSettings({ portable: true });
  await service.waitForCurrent();
  await service.portable.files.removePack();

  service.worker!.pause();
  await service.queue.enqueuePortableSync();

  await expect(service.withMaintenance(async () => 'cleaned')).resolves.toBe('cleaned');
  await vi.waitFor(() => access(service.portable.files.markdownPath));

  service.stop();
  await service.waitForCurrent();
});

it('refreshes the pack after cleanup, which may have deleted findings', async () => {
  const root = await mkdtemp(join(tmpdir(), 'portable-cleanup-'));
  roots.push(root);
  const service = new LearningService({ root, packWriter: true });
  await service.initialize();
  await service.updateSettings({ portable: true });
  await service.waitForCurrent();
  await service.portable.files.removePack();

  await service.withMaintenance(async () => undefined);

  await vi.waitFor(() => access(service.portable.files.markdownPath));

  service.stop();
  await service.waitForCurrent();
});

it('leaves the memory pack alone in a process that does not maintain it, such as codeberg-ask', async () => {
  const root = await mkdtemp(join(tmpdir(), 'portable-other-process-'));
  roots.push(root);
  const ask = new LearningService({ root });
  await ask.initialize();
  await ask.updateSettings({ portable: true });

  // The web app published a pack; this process must neither rewrite nor withdraw it.
  await mkdir(join(root, 'portable'), { recursive: true });
  await writeFile(ask.portable.files.markdownPath, '# from the app');
  await ask.queue.enqueuePortableSync();
  ask.worker!.wake();
  await ask.waitForCurrent();

  expect((await ask.queue.get(portableSyncJobId()))?.status).toBe('pending');

  // A note remembered in this process must not make it rebuild the pack either.
  await ask.updateSettings({ portableNotes: true });
  await ask.profile.update(() => [
    {
      id: 'profile-a',
      kind: 'preference',
      statement: 'Short.',
      evidence: 'short',
      source_interactions: [],
      created_at: 'd',
      updated_at: 'd',
    },
  ]);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(await readFile(ask.portable.files.markdownPath, 'utf8')).toBe('# from the app');

  await ask.updateSettings({ portable: false });
  expect(await readFile(ask.portable.files.markdownPath, 'utf8')).toBe('# from the app');

  ask.stop();
  await ask.waitForCurrent();
});
