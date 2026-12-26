import { readFileSync } from 'node:fs';
import { mkdtemp } from 'node:fs/promises';
import { RunJournal } from '../../web/runs/journal.js';
import { join } from 'node:path';
import { PerformanceObserver } from 'node:perf_hooks';
import { expect, it, vi } from 'vitest';
import { DaemonClient } from '../client.js';
import { ContextStore } from '../context/store.js';
import { recordToolExecutions, toolJournal } from '../runs/tools.js';
import { batchTool } from './batch.js';
import { daemonToolSource } from './daemon.js';
import { withToolTimeouts } from './timeout.js';

const url = process.env.AGENT_LOAD_URL;
const round = (n: number) => Number(n.toFixed(3));

function stats(samples: number[]) {
  samples.sort((a, b) => a - b);
  const pct = (p: number) => round(samples[Math.ceil(samples.length * p) - 1]);

  return { p50: pct(.5), p95: pct(.95) };
}

function memory() {
  const status = readFileSync('/proc/' + process.env.AGENT_LOAD_PID + '/status', 'utf8');
  const daemon = Number(status.match(/VmRSS:\s+(\d+)/)![1]);
  const node = process.memoryUsage.rss() / 1024;

  return { daemon, node, combined: node + daemon };
}

async function runner(store: ContextStore) {
  const daemon = new DaemonClient(url!);
  const tools = await daemonToolSource({ daemon }).tools();
  const { batch } = batchTool(recordToolExecutions(withToolTimeouts(tools, 600_000)), store);

  return (count: number, offset: number) => {
    const calls = Array.from({ length: count }, (_, i) => ({
      tool: 'file_outline', args: { repo: 'repo', path: 'file' + (offset + i) + '.rs' },
    }));

    return batch.execute!({ calls } as never, { toolCallId: String(offset), messages: [], context: undefined });
  };
}

async function trial(run: Awaited<ReturnType<typeof runner>>[], search: DaemonClient, size: number) {
  const latency: number[] = [];
  const queries: number[] = [];
  let indexing = 0;
  const peakKiB = memory();
  for (let i = 0; i < 20; i++) {
    if (i % 5 === 0 && (await search.health()).indexing) indexing++;
    const start = performance.now();
    const lookups = Promise.all(run.map((execute, j) => execute(Math.min(size, 8), j * 8)))
      .then((results) => {
        latency.push(performance.now() - start);

        return results;
      });
    const query = search.search('needle', { k: 1 }).then((hits) => {
      queries.push(performance.now() - start);
      expect(hits.length).toBe(1);
    });
    const [results] = await Promise.all([lookups, query]);
    const text = JSON.stringify(results);
    for (let j = 0; j < size; j++) expect(text).toContain('needle_' + j + '"');
    const rss = memory();
    for (const key of Object.keys(rss) as (keyof typeof rss)[]) peakKiB[key] = Math.max(peakKiB[key], rss[key]);
  }

  return { size, indexing, lookupMs: stats(latency), searchMs: stats(queries), peakKiB };
}

it.skipIf(!url)('measures model batches with concurrent search', async () => {
  const store = ContextStore.open(join(process.env.CODEBERG_HOME!, 'context'));
  const clients = await Promise.all([runner(store), runner(store)]);
  const journal = process.env.AGENT_LOAD_JOURNAL === '1'
    ? new RunJournal(await mkdtemp(join(process.env.CODEBERG_HOME!, 'journal-'))) : undefined;
  const search = new DaemonClient(url!);
  const gc: number[] = [];
  const observer = new PerformanceObserver((list) => gc.push(...list.getEntries().map((e) => e.duration)));
  observer.observe({ entryTypes: ['gc'] });
  const original = globalThis.fetch;
  let requests = 0;
  vi.stubGlobal('fetch', (input: URL, init: RequestInit) => {
    if (input.pathname.startsWith('/tools/')) requests++;

    return original(input, init);
  });
  try {
    for (const size of [4, 8, 16]) {
      for (let i = 0; i < 6; i++) {
        requests = 0;
        gc.length = 0;
        const run = () => trial(clients.slice(0, Math.ceil(size / 8)), search, size);
        const data = journal
          ? await toolJournal.run({ pending: new Set(), append: (entry) => journal.append(entry) }, run)
          : await run();
        if (i) console.log('LOAD', JSON.stringify({ ...data, requests, gcMs: gc.map(round) }));
      }
    }
  } finally {
    observer.disconnect();
    vi.unstubAllGlobals();
    await journal?.close();
  }
}, 120000);
