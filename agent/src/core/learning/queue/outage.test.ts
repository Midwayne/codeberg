import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it } from 'vitest';

import { DurableJobQueue } from '../queue.js';
import { MAX_ATTEMPTS, OUTAGE_COOLDOWN_MS } from './policy.js';

const roots: string[] = [];

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

async function queueAt(clock: { now: number }) {
  const root = await mkdtemp(join(tmpdir(), 'queue-outage-'));
  roots.push(root);

  return new DurableJobQueue(root, () => new Date(clock.now));
}

it('retries a job that used up its attempts in an outage, after a growing cool-down', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  const job = await queue.enqueueProfile('i-1');
  await queue.claim();
  await queue.fail(
    { ...job, status: 'processing', attempt_count: MAX_ATTEMPTS },
    'NETWORK_ERROR',
    'down',
  );

  expect(await queue.recoverAfterOutage()).toBe(0);

  clock.now += OUTAGE_COOLDOWN_MS + 1;
  expect(await queue.recoverAfterOutage()).toBe(1);
  expect(await queue.get(job.job_id)).toMatchObject({
    status: 'pending',
    attempt_count: 0,
    retry_cycles: 1,
  });

  await queue.claim();
  const again = (await queue.get(job.job_id))!;
  await queue.fail({ ...again, attempt_count: MAX_ATTEMPTS }, 'NETWORK_ERROR', 'down');

  clock.now += OUTAGE_COOLDOWN_MS + 1;
  expect(await queue.recoverAfterOutage()).toBe(0);

  clock.now += OUTAGE_COOLDOWN_MS;
  expect(await queue.recoverAfterOutage()).toBe(1);
});

it('leaves content failures failed', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  const job = await queue.enqueueProfile('i-1');
  await queue.claim();
  await queue.fail(
    { ...job, status: 'processing', attempt_count: MAX_ATTEMPTS },
    'INVALID_RESPONSE',
    'bad',
  );

  clock.now += 100 * OUTAGE_COOLDOWN_MS;
  expect(await queue.recoverAfterOutage()).toBe(0);
});

it('keeps a run-again request made while a job is being claimed, with a fresh retry count', async () => {
  const queue = await queueAt({ now: Date.now() });
  await queue.enqueueProfile('i-1');

  const [claimed] = await Promise.all([queue.claim(), queue.enqueueProfile('i-1')]);
  await queue.complete(claimed!);

  expect(await queue.get(claimed!.job_id)).toMatchObject({ status: 'pending', attempt_count: 0 });
});

it('keeps the retry count when a run fails with a rerun pending, so retries still run out', async () => {
  const queue = await queueAt({ now: Date.now() });
  await queue.enqueueProfile('i-1');
  const claimed = (await queue.claim())!;
  await queue.enqueueProfile('i-1');

  await queue.fail(claimed, 'NETWORK_ERROR', 'down');

  const job = await queue.get(claimed.job_id);
  expect(job).toMatchObject({ status: 'pending', attempt_count: 1 });
  expect(job?.next_attempt_at).toBeDefined();
  expect(job?.rerun_requested).toBeUndefined();
});

it('forgets past outages once a job succeeds', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  const job = await queue.enqueueProfile('i-1');
  await queue.claim();
  await queue.fail(
    { ...job, status: 'processing', attempt_count: MAX_ATTEMPTS },
    'NETWORK_ERROR',
    'down',
  );
  clock.now += OUTAGE_COOLDOWN_MS + 1;
  await queue.recoverAfterOutage();

  await queue.complete((await queue.claim())!);

  expect((await queue.get(job.job_id))?.retry_cycles).toBeUndefined();
});

it('runs a run-again request once more even after a final failure, keeping later enqueue values', async () => {
  const queue = await queueAt({ now: Date.now() });
  await queue.enqueueKnowledge('i-1', { sourceRefresh: true });
  const claimed = (await queue.claim())!;
  await queue.enqueueKnowledge('i-1', { requeueCompleted: true });

  await queue.fail(claimed, 'PERMANENT_ERROR', 'gone');

  expect(await queue.get(claimed.job_id)).toMatchObject({
    status: 'pending',
    source_refresh: false,
  });
});

it('keeps values a later enqueue wrote when a run fails and is retried', async () => {
  const queue = await queueAt({ now: Date.now() });
  await queue.enqueueKnowledge('i-1', { sourceRefresh: true });
  const claimed = (await queue.claim())!;
  await queue.enqueueKnowledge('i-1', { requeueCompleted: true });

  await queue.fail(claimed, 'NETWORK_ERROR', 'down');

  expect(await queue.get(claimed.job_id)).toMatchObject({
    status: 'pending',
    source_refresh: false,
  });
});
