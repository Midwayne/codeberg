import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { monitorEventLoopDelay } from 'node:perf_hooks';
import { expect, it } from 'vitest';
import { WebSessionStore } from '../web/sessions/store.js';
import { ContextStore } from './context/store.js';
import { grepContext } from './context/grep.js';
import { presentToolOutput } from './context/spill.js';
import { RequestUsage } from './request-budget/usage.js';

const replay = it.skipIf(!process.env.AGENT_MATRIX);

async function measure(label: string, operation: () => Promise<unknown>, count = 20) {
  await operation();
  const times: number[] = [];
  const delay = monitorEventLoopDelay({ resolution: 5 });
  delay.enable();
  const before = process.resourceUsage();
  let rss = 0;
  let heap = 0;
  for (let index = 0; index < count; index++) {
    const start = performance.now();
    await operation();
    times.push(performance.now() - start);
    const memory = process.memoryUsage();
    rss = Math.max(rss, memory.rss);
    heap = Math.max(heap, memory.heapUsed);
  }
  delay.disable();
  const after = process.resourceUsage();
  times.sort((a, b) => a - b);
  console.log(JSON.stringify({
    label, count, p50: times[Math.ceil(count / 2) - 1], p95: times[Math.ceil(count * 0.95) - 1],
    rss, heap, lagMs: delay.max / 1e6, writes: after.fsWrite - before.fsWrite,
    cpuMs: (after.userCPUTime + after.systemCPUTime - before.userCPUTime - before.systemCPUTime) / 1000,
  }));
}

async function temporary(run: (dir: string) => Promise<void>) {
  const dir = await mkdtemp(join(tmpdir(), 'agent-matrix-'));
  try {
    await run(dir);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

const user = (id: number) => ({
  role: 'user' as const, id: String(id), parts: [{ type: 'text' as const, text: 'ordinary text ' + id }],
});

replay('append and search across increasing history and collection sizes', async () => {
  const sqlite = Boolean(process.env.CODEBERG_AGENT_WORKER);
  await temporary(async (dir) => {
    const store = new WebSessionStore(dir, sqlite);
    for (const size of [10, 100, 500, 2000]) {
      const messages = Array.from({ length: size }, (_, i) => user(i));
      const id = 'long' + size;
      await store.upsert({ id, messages });
      await measure('append-' + size, async () => {
        messages.push(user(messages.length));
        await store.upsert({ id, messages });
      });
    }
  });

  await temporary(async (dir) => {
    const store = new WebSessionStore(dir, sqlite);
    let created = 0;
    for (const size of [100, 1000, 10000]) {
      while (created < size) {
        const id = String(++created);
        await store.upsert({ id, messages: [user(created)] });
      }
      await measure('miss-' + size, async () => expect(await store.search('absent')).toEqual([]));
      await measure('hit-' + size, async () => expect(await store.search('text ' + size)).toHaveLength(1));
    }
  });
}, 1800000);

replay('context misses, large tool outputs and concurrent prompt preparation', async () => {
  await temporary(async (dir) => {
    const store = ContextStore.open(dir);
    const block = ('x'.repeat(99) + '\n').repeat(250000);
    for (let i = 1; i <= 40; i++) {
      await store.writeRel('scan-' + i, block);
      if (i !== 4 && i !== 40) continue;
      await measure('grep-mb-' + (i * 25), async () => {
        expect(await grepContext(store, { pattern: 'never-here' })).toBe('no matches');
      });
    }
    for (const kb of [10, 100, 1000, 10000]) {
      const data = { content: 'x'.repeat(1000 * kb) };
      await measure('tool-kb-' + kb, () => presentToolOutput(store, 'local', {}, data));
    }
  });

  for (const size of [32, 128, 256]) {
    const prompt = Array.from({ length: size }, () => ({
      role: 'user' as const, content: [{ type: 'text' as const, text: 'x'.repeat(4096) }],
    }));
    for (const concurrency of [1, 4, 8]) {
      const agents = Array.from({ length: concurrency }, () => new RequestUsage());
      await measure('budget-' + size + 'k-agents-' + concurrency, async () => {
        await Promise.all(agents.map(async (agent) => {
          await new Promise<void>((resolve) => setImmediate(resolve));
          expect(agent.estimate({ prompt: prompt.slice() })).toBeGreaterThan(size * 1024);
        }));
      });
    }
  }
}, 1800000);
