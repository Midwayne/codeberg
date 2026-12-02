import { access, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Prompt } from '../../types.js';
import type { LearningSettings } from '../preferences.js';
import { ProfileStore } from '../profile/store.js';
import { DurableJobQueue } from '../queue.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact } from '../types.js';
import { KnowledgeWorker } from '../worker.js';
import { portableRewriteJobId } from './jobs.js';
import { PortableMemory } from './memory.js';
import { artifact, optedIn, rewriteReply } from './test-fixtures.js';

const roots: string[] = [];

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

/** Real queue, worker and files; only current knowledge and the learning model are stubbed. */
async function fixture(initial: KnowledgeArtifact[], settings: LearningSettings = optedIn) {
  const root = await mkdtemp(join(tmpdir(), 'portable-memory-'));
  roots.push(root);

  const current = { artifacts: initial, settings };
  const store = {
    root,
    currentKnowledgeArtifacts: async () => current.artifacts,
    interaction: async () => ({
      attempts: [
        { user_query: 'what does shipped mean?', answer: 'The carrier accepted the parcel.' },
      ],
      feedback: [],
    }),
  } as unknown as LearningStore;

  const generate = vi.fn(async (_prompt: Prompt) => rewriteReply);
  const queue = new DurableJobQueue(root);
  const profile = new ProfileStore(root);
  const worker = new KnowledgeWorker(
    store,
    queue,
    { generate },
    undefined,
    () => current.settings,
    undefined,
    undefined,
    profile,
  );
  const portable = new PortableMemory(store, profile, () => current.settings);

  return { current, generate, queue, worker, portable };
}

describe('portable memory jobs', () => {
  it('rewrites new findings in the background and keeps the pack file current', async () => {
    const { generate, queue, worker, portable } = await fixture([artifact()]);

    await queue.enqueuePortableSync();
    await worker.runUntilIdle();

    expect(generate).toHaveBeenCalledTimes(1);
    expect(JSON.parse(generate.mock.calls[0]![0].prompt)).toMatchObject({
      confirmed_question: 'what does shipped mean?',
    });

    const markdown = await readFile(portable.files.markdownPath, 'utf8');
    expect(markdown).toContain('| `orders.status` |');
    expect(JSON.parse(await readFile(portable.files.jsonPath, 'utf8'))).toMatchObject({
      pending: 0,
    });
  });

  it('follows other learning jobs: a finished profile job triggers a sync', async () => {
    const { queue, worker, portable } = await fixture([artifact()]);

    await queue.enqueueProfile('i-1');
    await worker.runUntilIdle();

    expect((await portable.files.list()).map((entry) => entry.source.artifact_id)).toEqual([
      'k-orders',
    ]);
  });

  it('rewrites only changed findings and removes rewrites of findings that are gone', async () => {
    const { current, generate, queue, worker, portable } = await fixture([artifact()]);
    await queue.enqueuePortableSync();
    await worker.runUntilIdle();

    await queue.enqueuePortableSync();
    await worker.runUntilIdle();
    expect(generate).toHaveBeenCalledTimes(1);

    current.artifacts = [artifact({ body: 'orders.status is shipped after pickup' })];
    await queue.enqueuePortableSync();
    await worker.runUntilIdle();
    expect(generate).toHaveBeenCalledTimes(2);

    current.artifacts = [];
    await queue.enqueuePortableSync();
    await worker.runUntilIdle();
    expect(await portable.files.list()).toEqual([]);
    expect(await readFile(portable.files.markdownPath, 'utf8')).toContain(
      'No confirmed memory is available yet.',
    );
  });

  it('does not retry a rewrite that failed for good until the finding changes', async () => {
    const { current, generate, queue, worker } = await fixture([artifact()]);
    generate.mockRejectedValueOnce(new Error('PERMANENT_ERROR: the model refused'));

    await queue.enqueuePortableSync();
    await worker.runUntilIdle();
    expect((await queue.get(portableRewriteJobId('k-orders')))?.status).toBe('failed');

    await queue.enqueuePortableSync();
    await worker.runUntilIdle();
    expect(generate).toHaveBeenCalledTimes(1);

    current.artifacts = [artifact({ body: 'changed' })];
    await queue.enqueuePortableSync();
    await worker.runUntilIdle();
    expect(generate).toHaveBeenCalledTimes(2);
  });

  it('leaves jobs queued and writes nothing until the user opts in', async () => {
    const { current, generate, queue, worker, portable } = await fixture([artifact()], {
      ...optedIn,
      portable: false,
    });

    await queue.enqueuePortableSync();
    await worker.runUntilIdle();

    expect(generate).not.toHaveBeenCalled();
    await expect(access(portable.files.markdownPath)).rejects.toThrow();

    current.settings = optedIn;
    await worker.runUntilIdle();
    expect(generate).toHaveBeenCalledTimes(1);
  });
});
