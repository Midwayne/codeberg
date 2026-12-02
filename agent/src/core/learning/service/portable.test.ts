import { access, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it } from 'vitest';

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
  const service = new LearningService({ root });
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
  const state = new LearningServiceState({ root });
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
