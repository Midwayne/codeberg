import { access, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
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
import { batchSignature, portableBackfillJobId } from './jobs.js';
import { PortableMemory } from './memory.js';
import { PortableStore } from './store.js';
import type { PortableEntry } from './types.js';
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
    currentKnowledgeArtifacts: vi.fn(async () => current.artifacts),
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
  const clock = { now: Date.now() };
  const queue = new DurableJobQueue(root, () => new Date(clock.now));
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

  return { clock, current, generate, queue, portable, store, sync, worker };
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
          {
            instruction: 'Post the summary',
            call: { index: 1, name: 'post', input: '```\ndone\n```', failed: false },
          },
          {
            instruction: 'Check nothing',
            call: { index: 2, name: 'noop', input: '', failed: false },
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
      steps: ['Query orders', 'Post the summary', 'Check nothing'],
      examples: [
        { description: 'Step 1 input for run_sql', text: 'SELECT id FROM orders' },
        { description: 'Step 2 input for post', text: '```\ndone\n```' },
      ],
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

  it('leaves an outage to the queue: the batch is retried with backoff, not set aside', async () => {
    const { clock, generate, portable, queue, sync, worker } = await fixture(findings(2));
    const unauthorized = Object.assign(new Error('unauthorized'), { statusCode: 401 });
    generate.mockRejectedValueOnce(unauthorized).mockRejectedValueOnce(unauthorized);

    await sync();
    clock.now += 2 * 60_000;
    await worker.runUntilIdle();

    expect(await queue.get(portableBackfillJobId())).toMatchObject({
      status: 'pending',
      attempt_count: 2,
      last_error_category: 'PROVIDER_UNAVAILABLE',
    });
    expect(await portable.files.skipped()).toEqual({});
  });

  it('sets aside a batch the provider refuses for good, and keeps porting the rest', async () => {
    const { current, generate, portable, sync } = await fixture(findings(7));
    generate.mockRejectedValueOnce(new Error('PERMANENT_ERROR: prompt too long'));

    await sync();
    expect(generate).toHaveBeenCalledTimes(2);
    expect(await portable.files.list()).toHaveLength(1);

    await sync();
    expect(generate).toHaveBeenCalledTimes(2);

    current.artifacts = [
      artifact({ id: 'k-0', slug: 'topic-0', body: 'changed' }),
      ...current.artifacts.slice(1),
    ];
    await sync();
    expect(generate).toHaveBeenCalledTimes(3);
  });

  it('does not restart a failed backfill on every sync, only once its batch changes', async () => {
    const { current, generate, queue, sync } = await fixture([artifact()]);
    // An outage that outlasts the job's attempts leaves it failed for the queue to retry later.
    generate.mockRejectedValue(new Error('fetch failed'));
    const job = await queue.enqueuePortableBackfill();
    await queue.claim('rewrite_portable');
    await queue.fail(
      {
        ...job,
        status: 'processing',
        attempt_count: 5,
        source_revision: batchSignature([artifact()]),
      },
      'NETWORK_ERROR',
      'down',
    );

    await sync();
    expect(generate).not.toHaveBeenCalled();
    expect((await queue.get(portableBackfillJobId()))?.status).toBe('failed');
    generate.mockImplementation(async ({ prompt }: Prompt) => batchReply(prompt));

    current.artifacts = [artifact({ body: 'changed' })];
    await sync();
    expect(generate).toHaveBeenCalledTimes(1);
  });

  it('sets aside a batch whose replies stay unusable, and keeps porting the rest', async () => {
    const { clock, generate, portable, sync, worker } = await fixture(findings(7));
    generate.mockResolvedValueOnce('not json').mockResolvedValueOnce('still not json');

    await sync();
    clock.now += 2 * 60_000;
    await worker.runUntilIdle();

    expect(generate).toHaveBeenCalledTimes(3);
    expect(await portable.files.list()).toHaveLength(1);
    expect(JSON.parse(await readFile(portable.files.jsonPath, 'utf8'))).toMatchObject({
      pending: 0,
      skipped: 6,
    });
  });

  it('keeps skip marks written by another sync while a backfill call was running', async () => {
    const { generate, portable, sync } = await fixture([artifact()]);
    generate.mockImplementationOnce(async ({ prompt }: Prompt) => {
      await portable.files.setSkipped({ 'k-elsewhere': 'print' });

      return batchReply(prompt, ['k-orders']);
    });

    await sync();

    expect(Object.keys(await portable.files.skipped()).sort()).toEqual(['k-elsewhere', 'k-orders']);
  });

  it('keeps paid rewrites even when recording skip marks fails', async () => {
    const { generate, portable, sync } = await fixture(findings(2));
    const locked = PortableStore.prototype.locked;
    let busy = false;
    const spy = vi.spyOn(PortableStore.prototype, 'locked').mockImplementation(function (
      this: PortableStore,
      run,
    ) {
      if (!busy) return locked.call(this, run);

      // Only the skip-mark write fails; publishing afterwards works.
      busy = false;

      return Promise.reject(new Error('disk full'));
    });
    generate.mockImplementationOnce(async ({ prompt }: Prompt) => {
      busy = true;

      return batchReply(prompt, ['k-1']);
    });

    await sync();
    spy.mockRestore();

    // The paid rewrite is kept, and the job fails rather than resending the rejected finding.
    expect((await portable.files.list()).map((entry) => entry.source.artifact_id)).toEqual(['k-0']);
    expect(generate).toHaveBeenCalledTimes(1);
  });

  it('checks findings against the code once per sync, not again when publishing', async () => {
    const { store, sync } = await fixture([artifact()]);
    await sync();
    vi.mocked(store.currentKnowledgeArtifacts).mockClear();

    await sync();

    expect(store.currentKnowledgeArtifacts).toHaveBeenCalledTimes(1);
  });

  it('publishes what is current after a backfill call, not what was current before it', async () => {
    const { current, generate, portable, sync } = await fixture(findings(2));
    generate.mockImplementationOnce(async ({ prompt }: Prompt) => {
      current.artifacts = current.artifacts.slice(0, 1);

      return batchReply(prompt);
    });

    await sync();

    const pack = JSON.parse(await readFile(portable.files.jsonPath, 'utf8'));
    expect(pack.entries.map((entry: PortableEntry) => entry.source.artifact_id)).toEqual(['k-0']);
  });

  it('needs two content failures in a row to set a batch aside; an outage before does not count', async () => {
    const { clock, generate, portable, queue, sync, worker } = await fixture(findings(1));
    const outage = Object.assign(new Error('unavailable'), { statusCode: 503 });
    generate.mockRejectedValueOnce(outage).mockResolvedValueOnce('not json');

    await sync();
    clock.now += 2 * 60_000;
    await worker.runUntilIdle();
    expect(await portable.files.skipped()).toEqual({});

    // The recorded error names its category once.
    const failed = await queue.get(portableBackfillJobId());
    expect(failed?.last_error?.match(/INVALID_RESPONSE/g)).toHaveLength(1);

    generate.mockResolvedValueOnce('still not json');
    clock.now += 10 * 60_000;
    await worker.runUntilIdle();
    expect(Object.keys(await portable.files.skipped())).toEqual(['k-0']);
  });

  it('gives a re-queued backfill a clean record, so an old failure is not counted as a try', async () => {
    const { generate, portable, queue, sync } = await fixture([artifact()]);
    const job = await queue.enqueuePortableBackfill();
    await queue.claim('rewrite_portable');
    await queue.fail(
      { ...job, status: 'processing', source_revision: 'an older batch' },
      'PERMANENT_ERROR',
      'old',
    );
    generate.mockResolvedValueOnce('not json');

    await sync();

    expect(await portable.files.skipped()).toEqual({});
  });

  it('does not count a disk error as an unusable reply when deciding to set a batch aside', async () => {
    const { clock, generate, portable, sync, worker } = await fixture(findings(1));
    vi.spyOn(PortableStore.prototype, 'put').mockRejectedValueOnce(new Error('disk full'));
    generate.mockResolvedValueOnce(batchReply(JSON.stringify({ findings: [{ id: 'k-0' }] })));
    generate.mockResolvedValueOnce('not json');

    await sync();
    clock.now += 2 * 60_000;
    await worker.runUntilIdle();

    expect(await portable.files.skipped()).toEqual({});
  });

  it('checks findings against the code three times per ported batch, not four', async () => {
    const { store, sync } = await fixture([artifact()]);

    await sync();

    // Sync scan (reused to publish), backfill scan, and the scan after its model call.
    expect(store.currentKnowledgeArtifacts).toHaveBeenCalledTimes(3);
  });

  it('sets a batch aside after the provider refuses it twice, such as a prompt too long', async () => {
    const { clock, generate, portable, sync, worker } = await fixture(findings(1));
    const refused = Object.assign(new Error('prompt is too long'), { statusCode: 400 });
    generate.mockRejectedValueOnce(refused).mockRejectedValueOnce(refused);

    await sync();
    expect(await portable.files.skipped()).toEqual({});

    clock.now += 2 * 60_000;
    await worker.runUntilIdle();
    expect(Object.keys(await portable.files.skipped())).toEqual(['k-0']);
  });

  it('survives a corrupt entry file by porting that finding again', async () => {
    const { generate, portable, sync } = await fixture([artifact()]);
    await sync();
    await writeFile(join(portable.files.directory, 'entries', 'k-orders.json'), '{"truncated');

    await sync();

    expect(generate).toHaveBeenCalledTimes(2);
    expect(await portable.files.list()).toHaveLength(1);
  });

  it('never lets an older build publish over a newer build or a withdrawal', async () => {
    const { portable } = await fixture([]);
    const files = portable.files;
    const allowed = () => true;

    const older = files.startBuild();
    const newer = files.startBuild();
    expect(await files.publish(newer, 'new', '{}', allowed)).toBe(true);
    expect(await files.publish(older, 'old', '{}', allowed)).toBe(false);
    expect(await readFile(files.markdownPath, 'utf8')).toBe('new');

    const beforeWithdrawal = files.startBuild();
    await files.removePack();
    expect(await files.publish(beforeWithdrawal, 'stale', '{}', allowed)).toBe(false);
    await expect(access(files.markdownPath)).rejects.toThrow();

    expect(await files.publish(files.startBuild(), 'again', '{}', allowed)).toBe(true);
  });

  it('writes nothing when sharing is turned off while a build is assembling', async () => {
    const { current, portable, store } = await fixture([artifact()]);
    vi.mocked(store.currentKnowledgeArtifacts).mockImplementationOnce(async () => {
      current.settings = { ...optedIn, portable: false };

      return current.artifacts;
    });

    await portable.build();

    await expect(access(portable.files.markdownPath)).rejects.toThrow();
  });

  it('ignores an entry file whose id is unusable instead of failing every sync', async () => {
    const { portable, sync } = await fixture([artifact()]);
    await mkdir(join(portable.files.directory, 'entries'), { recursive: true });
    await writeFile(
      join(portable.files.directory, 'entries', 'odd.json'),
      JSON.stringify({ source: { artifact_id: 'bad id/..' } }),
    );

    await sync();

    expect((await portable.files.list()).map((entry) => entry.source.artifact_id)).toEqual([
      'k-orders',
    ]);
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
