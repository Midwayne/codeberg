import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, expect, it, vi } from 'vitest';

import { CodebaseLearnings } from './learnings.js';
import { CodebaseLearningsStore } from './store.js';
import type { CodebaseStudyRuntime } from './types.js';

const dirs: string[] = [];
const DAY = 24 * 60 * 60_000;

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function fixture(options: { active?: boolean; commit?: string; study?: CodebaseStudyRuntime['study'] } = {}) {
  const root = await mkdtemp(join(tmpdir(), 'codeberg-codebase-'));
  dirs.push(root);

  const state = { active: options.active ?? true, commit: options.commit ?? 'aaa111' };
  const study = vi.fn(options.study ?? (async () => ({ notes: '## Map\n- src/index.ts — entry', files: ['src/index.ts'], outputTokens: 900, model: 'test:model' })));
  const learnings = new CodebaseLearnings({ root, runtime: { study }, active: () => state.active,
    repositories: async () => [{ path: '/repo', commit: state.commit }] });

  const settle = () => vi.waitFor(async () => expect((await learnings.status()).status).not.toBe('studying'));

  return { root, state, study, learnings, settle, store: new CodebaseLearningsStore(root) };
}

it('studies a project with no notes and gives chats the notes with the code they describe', async () => {
  const f = await fixture();

  await f.learnings.scheduleIfDue();
  await f.settle();

  const context = await f.learnings.context();
  expect(f.study).toHaveBeenCalledOnce();
  expect(context).toContain('src/index.ts — entry');
  expect(context).toContain('/repo@aaa111');
  expect(f.learnings.revision).toBe(1);
});

it('does nothing while off, and keeps saved notes out of chats', async () => {
  const f = await fixture({ active: false });
  await f.store.write({ status: 'ready', updated_at: '', studied_at: new Date().toISOString(), notes: 'saved' });

  await f.learnings.scheduleIfDue();

  expect(f.study).not.toHaveBeenCalled();
  expect(await f.learnings.context()).toBe('');
  await expect(f.learnings.request()).rejects.toThrow('Turn on Codebase learnings');
});

it('restudies only after a day and only when the code moved', async () => {
  const f = await fixture();
  await f.learnings.scheduleIfDue();
  await f.settle();
  const studied = Date.parse((await f.store.read()).studied_at!);

  await f.learnings.scheduleIfDue(studied + DAY + 1);
  f.state.commit = 'bbb222';
  await f.learnings.scheduleIfDue(studied + DAY - 1);
  expect(f.study).toHaveBeenCalledOnce();

  await f.learnings.scheduleIfDue(studied + DAY + 1);
  await f.settle();
  expect(f.study).toHaveBeenCalledTimes(2);
});

it('keeps the earlier notes when a study fails, and waits before retrying', async () => {
  const f = await fixture({ study: async () => { throw new Error('model unreachable'); } });
  await f.store.write({ status: 'ready', updated_at: '', studied_at: '2020-01-01T00:00:00.000Z', notes: 'earlier notes' });

  await f.learnings.scheduleIfDue();
  await f.settle();
  const failed = await f.learnings.status();

  expect(failed).toMatchObject({ status: 'failed', notes: 'earlier notes', error: expect.stringContaining('model unreachable') });
  await f.learnings.scheduleIfDue(Date.parse(failed.updated_at) + 60_000);
  expect(f.study).toHaveBeenCalledOnce();
});

it('treats a stopped or interrupted study as not studied, so it neither blocks retries nor shows as running', async () => {
  const f = await fixture({
    study: (signal) => new Promise((_, reject) => {
      if (signal.aborted) reject(signal.reason);

      signal.addEventListener('abort', () => reject(signal.reason));
    }),
  });
  await f.store.write({ status: 'ready', updated_at: '', studied_at: '2020-01-01T00:00:00.000Z', notes: 'earlier notes' });

  await f.learnings.scheduleIfDue();
  // Wait for the stopped study's last write, or it can land after the writes below.
  await f.learnings.stop();

  expect(await f.learnings.status()).toMatchObject({ status: 'ready', notes: 'earlier notes' });

  // A process that died mid-study leaves 'studying' on disk.
  await f.store.write({ status: 'studying', updated_at: '', notes: 'earlier notes' });
  expect((await f.learnings.status()).status).toBe('ready');
});

it('logs a study whose results cannot be saved instead of rejecting unhandled', async () => {
  const f = await fixture();
  vi.spyOn(CodebaseLearningsStore.prototype, 'write').mockRejectedValue(new Error('disk full'));

  await f.learnings.scheduleIfDue();
  await f.settle();

  expect((await f.learnings.status()).status).toBe('idle');
  vi.restoreAllMocks();
});

it('starts a new study at once after a stop, instead of waiting for the old one to wind down', async () => {
  const f = await fixture({ study: (signal) => new Promise((_, reject) => signal.addEventListener('abort', () => reject(signal.reason))) });

  await f.learnings.request();
  await vi.waitFor(() => expect(f.study).toHaveBeenCalledOnce());
  const first = f.learnings.stop();
  await f.learnings.request();

  await vi.waitFor(() => expect(f.study).toHaveBeenCalledTimes(2));
  expect((await f.learnings.status()).status).toBe('studying');

  // Let both studies wind down before the temporary directory is removed.
  await Promise.all([first, f.learnings.stop()]);
});

it('never lets a study that was stopped overwrite a newer study, even when it winds down late', async () => {
  let release!: () => void;
  const late = new Promise<void>((resolve) => { release = resolve; });
  let call = 0;
  const f = await fixture({
    study: async (signal) => {
      call++;
      if (call === 2) return { notes: 'new notes B', files: [], outputTokens: 1 };

      await late;
      throw signal.reason ?? new Error('stopped');
    },
  });
  await f.store.write({ status: 'ready', updated_at: '', studied_at: '2020-01-01T00:00:00.000Z', notes: 'old notes A' });

  await f.learnings.request();
  await vi.waitFor(() => expect(f.study).toHaveBeenCalledOnce());
  const stale = f.learnings.stop();
  await f.learnings.request();
  await vi.waitFor(async () => expect((await f.store.read()).notes).toBe('new notes B'));

  release();
  await stale;

  expect(await f.store.read()).toMatchObject({ status: 'ready', notes: 'new notes B' });
});

it('saves nothing from a study that was stopped just as it finished', async () => {
  let finish!: () => void;
  const done = new Promise<void>((resolve) => { finish = resolve; });
  const f = await fixture({ study: async () => {
    await done;

    return { notes: 'late notes', files: [], outputTokens: 1 };
  } });

  await f.learnings.request();
  await vi.waitFor(() => expect(f.study).toHaveBeenCalledOnce());
  const stopping = f.learnings.stop();
  finish();
  await stopping;

  expect((await f.store.read()).notes).toBeUndefined();
  expect(f.learnings.revision).toBe(0);
});
