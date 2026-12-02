import { access, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Prompt } from '../../types.js';
import type { LearningSettings } from '../preferences.js';
import { procedureBody } from '../procedure/render.js';
import { ProfileStore } from '../profile/store.js';
import { DurableJobQueue } from '../queue.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact } from '../types.js';
import { KnowledgeWorker } from '../worker.js';
import { portableBackfillJobId } from './jobs.js';
import { PortableMemory } from './memory.js';
import { artifact, batchReply, optedIn } from './test-fixtures.js';

const roots: string[] = [];

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

/** Real queue, worker and files; only current knowledge and the learning model are stubbed. */
async function fixture(initial: KnowledgeArtifact[], settings: LearningSettings = optedIn) {
  const root = await mkdtemp(join(tmpdir(), 'portable-memory-'));
  roots.push(root);

  const current = {
    artifacts: initial,
    settings,
    omit: [] as string[],
    stored: undefined as KnowledgeArtifact[] | undefined,
  };
  const store = {
    root,
    currentKnowledgeArtifacts: async () => current.artifacts,
    // Every saved finding, current or not; defaults to the current ones.
    knowledgeArtifacts: async () => current.stored ?? current.artifacts,
    interaction: async () => ({
      attempts: [
        { user_query: 'what does shipped mean?', answer: 'The carrier accepted the parcel.' },
      ],
      feedback: [],
    }),
  } as unknown as LearningStore;

  // Profile prompts get an empty profile update; backfill prompts get grounded entries.
  const generate = vi.fn(async ({ prompt }: Prompt) =>
    prompt.includes('"portable_memory"')
      ? batchReply(prompt, current.omit)
      : '{"add":[],"update":[],"remove":[]}',
  );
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

  const sync = async () => {
    await queue.enqueuePortableSync();
    await worker.runUntilIdle();
  };

  return { current, generate, queue, portable, sync, worker };
}

function findings(count: number): KnowledgeArtifact[] {
  return Array.from({ length: count }, (_, index) =>
    artifact({ id: `k-${index}`, slug: `topic-${index}` }),
  );
}

describe('porting existing knowledge', () => {
  it('backfills existing findings in batches of six per model call and publishes the pack', async () => {
    const { generate, portable, sync } = await fixture(findings(8));

    await sync();

    expect(generate).toHaveBeenCalledTimes(2);
    expect(JSON.parse(generate.mock.calls[0]![0].prompt).findings).toHaveLength(6);
    expect(JSON.parse(generate.mock.calls[0]![0].prompt).findings[0]).toMatchObject({
      confirmed_question: 'what does shipped mean?',
    });

    const pack = JSON.parse(await readFile(portable.files.jsonPath, 'utf8'));
    expect(pack).toMatchObject({ pending: 0 });
    expect(pack.entries).toHaveLength(8);
    expect(await readFile(portable.files.markdownPath, 'utf8')).toContain('| `orders.status` |');
  });

  it('starts each backfill batch with a clean retry count, so a late 429 is still retried', async () => {
    const { generate, queue, sync } = await fixture(findings(19));

    await sync();

    expect(generate).toHaveBeenCalledTimes(4);
    expect((await queue.get(portableBackfillJobId()))?.attempt_count).toBe(1);
  });

  it('converts procedures without a model call', async () => {
    const procedure = artifact({
      id: 'p-1',
      slug: 'p-1',
      title: 'Find live orders',
      category: 'procedures',
      claims: [],
      verification: 'user',
      body: procedureBody({
        slug: 'p-1',
        title: 'Find live orders',
        when_to_use: 'Listing live orders',
        inputs: ['A date range'],
        steps: [
          {
            instruction: 'Query orders',
            call: { index: 0, name: 'run_sql', input: 'SELECT id FROM orders', failed: false },
          },
        ],
        done_when: 'Every live order is listed',
        rules: [{ statement: 'Skip deleted customers', evidence: 'always skip deleted customers' }],
        never: [{ statement: 'Query the primary', evidence: 'never query the primary database' }],
      }),
    });
    const { generate, portable, sync } = await fixture([procedure]);

    await sync();

    expect(generate).not.toHaveBeenCalled();
    const [entry] = await portable.files.list();
    expect(entry).toMatchObject({
      kind: 'procedure',
      summary: 'Listing live orders',
      steps: ['Query orders'],
      examples: [{ description: 'Step 1 input for run_sql', text: 'SELECT id FROM orders' }],
      caveats: [
        'Skip deleted customers (user said: “always skip deleted customers”)',
        'Never: Query the primary (user said: “never query the primary database”)',
      ],
    });
  });

  it('rewrites only changed findings and removes entries for findings that are gone', async () => {
    const { current, generate, portable, sync } = await fixture([artifact()]);
    await sync();
    await sync();
    expect(generate).toHaveBeenCalledTimes(1);

    current.artifacts = [artifact({ body: 'orders.status is shipped after pickup' })];
    await sync();
    expect(generate).toHaveBeenCalledTimes(2);

    current.artifacts = [];
    await sync();
    expect(await portable.files.list()).toEqual([]);
    expect(await readFile(portable.files.markdownPath, 'utf8')).toContain(
      'No confirmed memory is available yet.',
    );
  });

  it('does not retry a finding the model could not ground until it changes', async () => {
    const { current, generate, portable, sync } = await fixture([artifact()]);
    current.omit = ['k-orders'];

    await sync();
    await sync();
    expect(generate).toHaveBeenCalledTimes(1);

    current.omit = [];
    current.artifacts = [artifact({ body: 'changed' })];
    await sync();
    expect(generate).toHaveBeenCalledTimes(2);
    expect(await portable.files.list()).toHaveLength(1);
  });

  it('sets aside a batch that failed for good so the rest of the backlog keeps moving', async () => {
    const { current, generate, portable, queue, sync } = await fixture(findings(7));
    generate.mockRejectedValueOnce(new Error('PERMANENT_ERROR: the model refused'));

    await sync();
    expect((await queue.get(portableBackfillJobId()))?.status).toBe('failed');

    await sync();
    expect(generate).toHaveBeenCalledTimes(2);
    expect((await portable.files.list()).map((entry) => entry.source.artifact_id)).toEqual(['k-6']);
    expect(JSON.parse(await readFile(portable.files.jsonPath, 'utf8'))).toMatchObject({
      pending: 0,
      skipped: 6,
    });

    current.artifacts = [
      artifact({ id: 'k-0', slug: 'topic-0', body: 'changed' }),
      ...current.artifacts.slice(1),
    ];
    await sync();
    expect(generate).toHaveBeenCalledTimes(3);
  });

  it('keeps ported entries while knowledge is off or a finding is stale, so they return without calls', async () => {
    const all = findings(2);
    const { current, generate, portable, sync } = await fixture(all);
    await sync();

    current.stored = all;
    current.artifacts = [all[0]!];
    current.settings = { ...optedIn, knowledge: false };
    await sync();
    expect(await portable.files.list()).toHaveLength(2);

    current.artifacts = all;
    current.settings = optedIn;
    await sync();
    expect(generate).toHaveBeenCalledTimes(1);
    expect(JSON.parse(await readFile(portable.files.jsonPath, 'utf8')).entries).toHaveLength(2);
  });

  it('keeps the worker running when queueing the follow-up sync fails', async () => {
    const { queue, worker } = await fixture([artifact()]);
    vi.spyOn(queue, 'enqueuePortableSync').mockRejectedValueOnce(new Error('disk full'));

    const job = await queue.enqueueProfile('i-1');
    await worker.runUntilIdle();

    expect((await queue.get(job.job_id))?.status).toBe('completed');
  });

  it('leaves jobs queued and writes nothing until the user opts in', async () => {
    const { current, generate, portable, sync, worker } = await fixture([artifact()], {
      ...optedIn,
      portable: false,
    });

    await sync();

    expect(generate).not.toHaveBeenCalled();
    await expect(access(portable.files.markdownPath)).rejects.toThrow();

    current.settings = optedIn;
    await worker.runUntilIdle();
    expect(generate).toHaveBeenCalledTimes(1);
  });

  it('follows other learning jobs: a finished profile job triggers a sync', async () => {
    const { portable, queue, worker } = await fixture([artifact()]);

    await queue.enqueueProfile('i-1');
    await worker.runUntilIdle();

    expect((await portable.files.list()).map((entry) => entry.source.artifact_id)).toEqual([
      'k-orders',
    ]);
  });
});
