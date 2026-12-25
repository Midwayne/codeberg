import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { it, expect } from 'vitest';
import type { LanguageModelV4Message } from '@ai-sdk/provider';

import { DatasetStoreState } from './learning/datasets/state.js';
import { LearningStore } from './learning/store.js';
import { list } from './learning/datasets/storage.js';
import { RequestUsage } from './request-budget/usage.js';
import { WebSessionStore } from '../web/sessions/store.js';

const replay = it.skipIf(!process.env.AGENT_REPLAY);

replay('replays provider accounting across immutable prefixes', () => {
  const usage = new RequestUsage();
  const prompt: LanguageModelV4Message[] = Array.from({ length: 128 }, (_, i) => ({
    role: 'tool', content: [{ type: 'tool-result', toolName: 'read_file', toolCallId: String(i),
      output: { type: 'json', value: { text: 'a'.repeat(4096) } } }],
  }));
  for (let trial = 0; trial < 6; trial++) {
    const start = performance.now();
    for (let i = 0; i < 20; i++) {
      expect(usage.estimate({ prompt: [...prompt, { role: 'user', content: [{ type: 'text', text: String(i) }] }] }))
        .toBeGreaterThan(128000);
    }
    if (trial) console.log('budget', Math.round(performance.now() - start));
  }
}, 60000);

replay('replays bulk learning reads', async () => {
  const root = await mkdtemp(join(tmpdir(), 'agent-bulk-'));
  const state = new DatasetStoreState(new LearningStore(root));
  const dir = join(root, 'datasets', 'eval');
  try {
    await mkdir(dir, { recursive: true });
    for (let i = 0; i < 1000; i++) {
      await writeFile(join(dir, i + '.json'), JSON.stringify({ id: i, query: 'a'.repeat(1000) }));
    }
    for (let trial = 0; trial < 6; trial++) {
      const start = performance.now();
      expect(await list(state, 'eval')).toHaveLength(1000);
      if (trial) console.log('dataset', Math.round(performance.now() - start));
    }
  } finally {
    await rm(root, { force: true, recursive: true });
  }
}, 60000);

replay('compares session append and miss across stores', async () => {
  for (const sqlite of [false, true]) {
    if (sqlite && !process.env.CODEBERG_AGENT_WORKER) continue;
    const dir = await mkdtemp(join(tmpdir(), 'agent-saves-'));
    const store = new WebSessionStore(dir, sqlite);
    const messages = Array.from({ length: 500 }, (_, i) => ({
      id: String(i), role: 'user' as const, parts: [{ type: 'text' as const, text: 'word '.repeat(800) }],
    }));
    try {
      await store.upsert({ id: 'long', messages });
      for (let trial = 0; trial < 6; trial++) {
        messages.push({ ...messages[0], id: 'new' + trial });
        const start = performance.now();
        await store.upsert({ id: 'long', messages });
        const saved = performance.now();
        expect(await store.search('absent')).toEqual([]);
        if (trial) console.log('sqlite', sqlite, Math.round(saved - start), Math.round(performance.now() - saved));
      }
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  }
}, 90000);
