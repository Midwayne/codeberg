import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { writeJsonImmutable } from '../fs.js';
import { DatasetStore } from './datasets.js';
import * as dedup from './dedup.js';
import { exportDataset } from './export.js';
import { LearningStore } from './store.js';

it('checks only approved training attempts against held-out families and excludes overlaps', async () => {
  const root = await mkdtemp(join(tmpdir(), 'training-export-'));
  const store = new LearningStore(root, async () => []);
  const datasets = new DatasetStore(store);
  const queries = ['Trace payment retries', 'Find inventory availability', 'List shipping zones'];

  try {
    for (const [index, query] of queries.entries()) {
      const [attempt] = await store.recordSession(String(index), [
        { id: 'question', role: 'user', parts: [{ type: 'text', text: query }] },
        { id: 'reply', role: 'assistant', parts: [{ type: 'text', text: 'See the handler.' }] },
      ]);

      await store.recordFeedback({ attemptId: attempt.attempt_id, rating: 3, label: 'solved' });
      if (index === 2) continue;

      const examples = await datasets.extract(attempt.interaction_id);
      const sft = examples.find((row) => row.kind === 'sft')!;
      await datasets.promote(sft.id, 'training', { provenance: 'user_confirmed' });
    }

    // Simulate an overlapping historical evaluation reservation predating the promotion guard.
    await writeJsonImmutable(join(root, 'datasets', 'eval', 'reserved.json'), {
      source_interaction_id: 'legacy',
      query: 'Where is inventoryAvailability?',
      payload: {},
    });

    const comparisons = vi.spyOn(dedup, 'sameTaskFamily');
    const rows = await exportDataset(store, 'openai-chat');

    expect(rows).toMatchObject([{ messages: [{ content: queries[0] }, { content: 'See the handler.' }] }]);
    expect(comparisons.mock.calls.map(([, attempt]) => attempt.query)).toEqual(queries.slice(0, 2));
  } finally {
    vi.restoreAllMocks();
    await rm(root, { recursive: true, force: true });
  }
});
