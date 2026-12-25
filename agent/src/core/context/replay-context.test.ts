import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { it, expect } from 'vitest';

import { ContextStore } from './store.js';
import { grepContext } from './grep.js';
import { tailContext } from './tail.js';
import { readContext } from './read.js';

it.skipIf(!process.env.AGENT_REPLAY)('replays late context reads, misses and tails', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'context-replay-'));
  try {
    const store = ContextStore.open(dir);
    const path = await store.writeRel('sample', ('x'.repeat(99) + '\n').repeat(100000) + 'last');
    for (let trial = 0; trial < 6; trial++) {
      const start = performance.now();
      expect(await grepContext(store, { path, pattern: 'absent' })).toBe('no matches');
      const grep = performance.now();
      expect(await readContext(store, path, 100001)).toBe('100001|last');
      const read = performance.now();
      expect(await tailContext(store, path, 1)).toBe('100001|last');
      if (trial) console.log([grep - start, read - grep, performance.now() - read].map(Math.round));
    }
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}, 90000);
