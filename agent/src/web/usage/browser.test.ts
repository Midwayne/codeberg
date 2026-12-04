import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it } from 'vitest';

import type { CatalogModel } from '../../core/model-types.js';
import { browserUsageTracker } from './browser.js';
import { UsageStore } from './store.js';

const priced = { key: 'openai:fast', model: 'openai:gpt-6-luna', pricing: { input: 1, output: 2 } } as CatalogModel;

it('records Browser Use tasks as their own activity, priced from the catalog entry that sends the same model', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'codeberg-browser-usage-'));

  try {
    const store = new UsageStore(dir);
    const track = browserUsageTracker(store, { current: async () => ({ models: [priced] }) },
      { id: 'project', name: 'Project', roots: [] });
    const usage = { inputTokens: 1_000_000, outputTokens: 500_000, cacheReadTokens: 0, cacheWriteTokens: 0 };

    await track('openai:gpt-6-luna', usage);
    await track('anthropic:unlisted', usage);

    const rows = await store.read('2020-01-01', '2100-01-01');
    const listed = rows.find((row) => row.model === 'openai:gpt-6-luna')!;
    const unlisted = rows.find((row) => row.model === 'anthropic:unlisted')!;

    expect(rows.every((row) => row.kind === 'browser' && row.project === 'project')).toBe(true);
    expect(listed).toMatchObject({ key: 'openai:fast', inputTokens: 1_000_000, outputTokens: 500_000, costUsd: 2 });

    // Without catalog prices the cost stays unknown, so the UI can estimate it.
    expect(unlisted).toMatchObject({ key: 'anthropic:unlisted', costUsd: null });
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
