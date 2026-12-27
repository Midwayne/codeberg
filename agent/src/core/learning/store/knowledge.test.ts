import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { writeAtomic } from '../../fs.js';
import { LearningStore, serializeArtifact } from '../store.js';
import type { KnowledgeArtifact } from '../types.js';

vi.mock('node:fs/promises', { spy: true });

it('skips history and repository checks until an active note has a source interaction', async () => {
  const root = await mkdtemp(join(tmpdir(), 'knowledge-search-'));
  const repositories = vi.fn(async () => []);
  const store = new LearningStore(root, repositories);
  const events = join(root, 'events', '2026-01-01.jsonl');
  const note = join(root, 'knowledge', 'flows', 'shipping.md');

  const artifact: KnowledgeArtifact = {
    id: 'shipping',
    title: 'Shipping',
    category: 'flows',
    slug: 'shipping',
    created_at: '2026-01-01',
    updated_at: '2026-01-01',
    last_verified_at: '2026-01-01',
    repositories: [],
    source_interactions: ['order'],
    source_commits: {},
    confidence: 'medium',
    status: 'archived',
    body: 'Shipping and tracking',
  };

  try {
    await writeAtomic(events, '');
    expect(await store.searchKnowledge('shipping')).toEqual([]);

    await writeAtomic(note, serializeArtifact(artifact));
    expect(await store.searchKnowledge('shipping', 10, { includeUnverified: true })).toEqual([]);

    await writeAtomic(note, serializeArtifact({ ...artifact, status: 'active', source_interactions: [] }));
    expect(await store.searchKnowledge('shipping')).toEqual([]);
    expect(await store.searchKnowledge('shipping', 10, { includeUnverified: true })).toMatchObject([
      { artifact: { status: 'needs_verification' } },
    ]);
    expect(repositories).not.toHaveBeenCalled();
    expect(vi.mocked(readFile).mock.calls.some(([path]) => path === events)).toBe(false);

    await writeAtomic(note, serializeArtifact({ ...artifact, status: 'active' }));
    expect(await store.searchKnowledge('shipping')).toEqual([]);
    expect(repositories).toHaveBeenCalledOnce();
    expect(vi.mocked(readFile).mock.calls.some(([path]) => path === events)).toBe(true);

    repositories.mockRejectedValueOnce(new Error('repository lookup failed'));
    await expect(store.searchKnowledge('shipping')).rejects.toThrow('repository lookup failed');
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
