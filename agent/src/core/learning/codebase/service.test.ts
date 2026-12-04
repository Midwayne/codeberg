import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, expect, it, vi } from 'vitest';

import { LearningService } from '../service.js';

const roots: string[] = [];

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

it('studies once the switch is turned on, and gives chats the notes only while it stays on', async () => {
  const root = await mkdtemp(join(tmpdir(), 'codebase-service-'));
  roots.push(root);
  const study = vi.fn(async () => ({ notes: 'Entry point: src/main.ts', files: ['src/main.ts'], outputTokens: 10 }));
  const service = new LearningService({ root, codebaseStudy: { study } });
  await service.initialize();

  expect(service.settings.codebaseLearnings).toBe(false);
  expect(study).not.toHaveBeenCalled();

  const before = service.settingsRevision;
  await service.updateSettings({ codebaseLearnings: true });
  await vi.waitFor(async () => expect(await service.codebase.context()).toContain('Entry point: src/main.ts'));
  expect(service.settingsRevision).toBeGreaterThan(before + 1);

  await service.updateSettings({ codebaseLearnings: false });
  expect(await service.codebase.context()).toBe('');
  expect(study).toHaveBeenCalledOnce();

  service.stop();
  await service.waitForCurrent();
});

it('stops a running study when the switch is turned off, so it spends no more tokens', async () => {
  const root = await mkdtemp(join(tmpdir(), 'codebase-service-'));
  roots.push(root);
  let signal: AbortSignal | undefined;
  const study = vi.fn((abort: AbortSignal) => new Promise<never>((_, reject) => {
    signal = abort;
    abort.addEventListener('abort', () => reject(abort.reason));
  }));
  const service = new LearningService({ root, codebaseStudy: { study } });
  await service.initialize();

  await service.updateSettings({ codebaseLearnings: true });
  await vi.waitFor(() => expect(study).toHaveBeenCalledOnce());

  await service.updateSettings({ codebaseLearnings: false });

  expect(signal?.aborted).toBe(true);
  await vi.waitFor(async () => expect((await service.codebase.status()).status).toBe('idle'));

  service.stop();
  await service.waitForCurrent();
});

it('keeps giving chats the notes during maintenance, while holding back new studies', async () => {
  const root = await mkdtemp(join(tmpdir(), 'codebase-service-'));
  roots.push(root);
  const study = vi.fn(async () => ({ notes: 'Entry point: src/main.ts', files: [], outputTokens: 10 }));
  const service = new LearningService({ root, codebaseStudy: { study } });
  await service.initialize();
  await service.updateSettings({ codebaseLearnings: true });
  await vi.waitFor(async () => expect(await service.codebase.context()).toContain('Entry point'));

  await service.withMaintenance(async () => {
    expect(await service.codebase.context()).toContain('Entry point');
    await expect(service.codebase.request()).rejects.toThrow('maintenance');
  });

  service.stop();
  await service.waitForCurrent();
});
