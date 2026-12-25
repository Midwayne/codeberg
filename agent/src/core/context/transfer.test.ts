import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { hash } from '../message-fingerprint.js';
import { ContextStore } from './store.js';
import { outputScope, transfer } from './transfer.js';
import { spillPreview } from './spill.js';

it('publishes the full payload before preview and consumes a ticket only for the outer tool', async () => {
  const root = await mkdtemp(join(tmpdir(), 'transfer-'));
  vi.stubEnv('CODEBERG_HOME', root);
  vi.stubEnv('CODEBERG_AGENT_WORKER', '/test');
  try {
    const store = ContextStore.open(join(root, 'context'));
    const text = 'a'.repeat(25000);
    const digest = hash(text);
    const file = join(store.root, 'tools', 'grep-' + digest.slice(0, 16) + '.txt');
    await outputScope.run({ store, name: 'grep', limit: 4000 }, async () => {
      const raw = await transfer('read_file', async (budget) => ({ result: budget ?? 'inline' }));
      expect(raw.result).toBe('inline');
      const response = await transfer('grep', async (budget) => {
        await writeFile(join(root, '.transfers', budget!.ticket, 'body'), text);

        return { result: null, spill: {
          chars: text.length, bytes: text.length, head: text.slice(0, 2000), tail: text.slice(-1500),
          count: 2, evidence: [], digest,
        } };
      });
      expect(response.result).toEqual(spillPreview(file, text, 2000, 1500, 2));
    });
    expect(await readFile(file, 'utf8')).toBe(text);
    expect(await readdir(join(root, '.transfers'))).toEqual([]);
  } finally {
    vi.unstubAllEnvs();
    await rm(root, { recursive: true, force: true });
  }
});
