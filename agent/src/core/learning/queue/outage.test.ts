import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, expect, it } from 'vitest';

import { classifyFailure, DurableJobQueue } from '../queue.js';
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

it('retries only clear outages, never unrecognized errors or missing files', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  const categories = ['PROVIDER_UNAVAILABLE', 'MODEL_ERROR', 'REPOSITORY_UNAVAILABLE'] as const;

  for (const [index, category] of categories.entries()) {
    const job = await queue.enqueueProfile(`i-${index}`);
    await queue.claim('extract_profile', (pending) => pending.job_id === job.job_id);
    await queue.fail({ ...job, status: 'processing', attempt_count: MAX_ATTEMPTS }, category, 'x');
  }

  clock.now += OUTAGE_COOLDOWN_MS + 1;

  expect(await queue.recoverAfterOutage()).toBe(1);
  expect((await queue.list('pending')).map((job) => job.last_error_category)).toEqual([
    'PROVIDER_UNAVAILABLE',
  ]);
});

it('classifies provider outages and rejected keys as fixable outside the job', () => {
  const status = (statusCode: number) => Object.assign(new Error('request failed'), { statusCode });

  expect(classifyFailure(status(503))).toBe('PROVIDER_UNAVAILABLE');
  expect(classifyFailure(status(401))).toBe('PROVIDER_UNAVAILABLE');
  expect(classifyFailure(new Error('Overloaded'))).toBe('PROVIDER_UNAVAILABLE');
  expect(classifyFailure(new TypeError('x is undefined'))).toBe('MODEL_ERROR');
});

it('stops a job that keeps crashing the process instead of rerunning it forever', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  const job = await queue.enqueueProfile('i-1');

  for (let run = 0; run < MAX_ATTEMPTS; run++) {
    await queue.claim();
    clock.now += 11 * 60_000; // the lease expires: the process died mid-run
    await queue.recoverExpired();
  }

  expect(await queue.get(job.job_id)).toMatchObject({
    status: 'failed',
    last_error_category: 'PROCESS_CRASH',
  });

  clock.now += 100 * OUTAGE_COOLDOWN_MS;
  expect(await queue.recoverAfterOutage()).toBe(0);
});

it('runs a run-again request soon after a temporary failure, keeping the retry count', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  await queue.enqueueProfile('i-1');
  const claimed = (await queue.claim())!;
  await queue.enqueueProfile('i-1');

  await queue.fail(claimed, 'NETWORK_ERROR', 'down');

  const job = await queue.get(claimed.job_id);
  expect(job).toMatchObject({ status: 'pending', attempt_count: 1 });
  expect(Date.parse(job!.next_attempt_at!)).toBeLessThanOrEqual(clock.now);
});

it('records a crash, not an outage, when an interrupted retry runs out of attempts', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  const job = await queue.enqueueProfile('i-1');
  await queue.claim();
  await queue.fail({ ...job, status: 'processing', attempt_count: 1 }, 'NETWORK_ERROR', 'down');

  for (let run = 1; run < MAX_ATTEMPTS; run++) {
    clock.now += 5 * 60 * 60_000;
    await queue.claim();
    clock.now += 11 * 60_000;
    await queue.recoverExpired();
  }

  // A job that may be crashing the process is never restarted as an outage.
  expect(await queue.get(job.job_id)).toMatchObject({
    status: 'failed',
    last_error_category: 'PROCESS_CRASH',
  });

  clock.now += 100 * OUTAGE_COOLDOWN_MS;
  expect(await queue.recoverAfterOutage()).toBe(0);
});

it('still runs a run-again request made before a crash on the final attempt', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  const job = await queue.enqueueProfile('i-1');

  for (let run = 0; run < MAX_ATTEMPTS; run++) {
    await queue.claim();
    if (run === MAX_ATTEMPTS - 1) await queue.enqueueProfile('i-1');
    clock.now += 11 * 60_000;
    await queue.recoverExpired();
  }

  expect(await queue.get(job.job_id)).toMatchObject({ status: 'pending', attempt_count: 0 });
});
it('does not read numbers in paths or messages as provider outages', () => {
  expect(classifyFailure(new Error("ENOENT: no such file, open '/repos/503/x.ts'"))).toBe(
    'REPOSITORY_UNAVAILABLE',
  );
  expect(classifyFailure(new Error('schema mismatch at index 502'))).toBe('INVALID_RESPONSE');
});

it('gives a job rerun after a success a clean error record', async () => {
  const clock = { now: Date.now() };
  const queue = await queueAt(clock);
  await queue.enqueueProfile('i-1');
  const first = (await queue.claim())!;
  await queue.fail(first, 'INVALID_RESPONSE', 'bad reply');

  clock.now += 2 * 60_000;
  const second = (await queue.claim())!;
  await queue.enqueueProfile('i-1');
  await queue.complete(second);

  const job = await queue.get(first.job_id);
  expect(job).toMatchObject({ status: 'pending', attempt_count: 0 });
  expect(job?.last_error_category).toBeUndefined();
});
