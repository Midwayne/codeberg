import { describe, expect, it } from 'vitest';

import { DEFAULT_LEARNING_SETTINGS, type LearningSettings } from '../preferences.js';
import type { ProfileNote } from '../profile/types.js';
import type { ProfileStore } from '../profile/store.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact } from '../types.js';
import { consolidatePortableMemory } from './consolidate.js';
import { loadPortableMemory, readPortableFormat } from './load.js';
import { renderPortableMarkdown } from './markdown.js';

const optedIn: LearningSettings = { ...DEFAULT_LEARNING_SETTINGS, portable: true };

function artifact(overrides: Partial<KnowledgeArtifact>): KnowledgeArtifact {
  return {
    id: 'k-auth',
    title: 'Authentication',
    category: 'services',
    slug: 'authentication',
    created_at: '2026-01-01T00:00:00.000Z',
    updated_at: '2026-01-02T00:00:00.000Z',
    last_verified_at: '2026-01-02T00:00:00.000Z',
    repositories: ['api'],
    source_interactions: ['i-1'],
    source_commits: { api: 'aaa111' },
    claims: [
      {
        statement: 'Sessions are signed with HMAC',
        evidence: [
          {
            repo: 'api',
            path: 'auth/session.go',
            symbol: 'Sign',
            quote: 'hmac.New(sha256.New, key)',
          },
        ],
      },
    ],
    confidence: 'high',
    status: 'active',
    body: '## Definition\nSessions are signed (api/auth/session.go)',
    ...overrides,
  };
}

const note: ProfileNote = {
  id: 'profile-usd',
  kind: 'convention',
  statement: 'Amounts are always in USD',
  evidence: 'remember that amounts are always in USD',
  source_interactions: [],
  created_at: '2026-01-01T00:00:00.000Z',
  updated_at: '2026-01-03T00:00:00.000Z',
};

describe('consolidatePortableMemory', () => {
  it('keeps only active, unmerged entries in enabled categories, newest per topic', () => {
    const pack = consolidatePortableMemory(
      [
        artifact({ id: 'old', updated_at: '2026-01-01T00:00:00.000Z' }),
        artifact({ id: 'new', updated_at: '2026-01-05T00:00:00.000Z' }),
        artifact({ id: 'stale', slug: 'stale', status: 'needs_verification' }),
        artifact({ id: 'merged', slug: 'merged', merged_into: 'new' }),
        artifact({ id: 'flow', slug: 'flow', category: 'flows' }),
      ],
      [],
      { ...optedIn, categories: { ...optedIn.categories, flows: false } },
    );

    expect(pack.entries.map((entry) => entry.id)).toEqual(['new']);
  });

  it('orders by category then confidence and resolves related ids to titles in the pack', () => {
    const pack = consolidatePortableMemory(
      [
        artifact({
          id: 'p',
          slug: 'p',
          title: 'Deploy',
          category: 'procedures',
          claims: [],
          body: 'Run make',
        }),
        artifact({
          id: 'low',
          slug: 'low',
          title: 'Cache',
          confidence: 'low',
          related_ids: ['high', 'gone'],
        }),
        artifact({ id: 'high', slug: 'high', title: 'Auth' }),
      ],
      [],
      optedIn,
    );

    expect(pack.entries.map((entry) => entry.id)).toEqual(['high', 'low', 'p']);
    expect(pack.entries[1].related).toEqual(['Auth']);
    expect(pack.entries[2]).toMatchObject({
      provenance: 'user_confirmed',
      text: 'Run make',
      facts: [],
    });
    expect(pack.entries[0]).toMatchObject({ provenance: 'source_verified' });
    expect(pack.entries[0].text).toBeUndefined();
  });

  it('records the newest commit per repository', () => {
    const pack = consolidatePortableMemory(
      [
        artifact({
          id: 'a',
          slug: 'a',
          updated_at: '2026-01-09T00:00:00.000Z',
          source_commits: { api: 'new' },
        }),
        artifact({
          id: 'b',
          slug: 'b',
          updated_at: '2026-01-01T00:00:00.000Z',
          source_commits: { api: 'old', web: 'w1' },
        }),
      ],
      [],
      optedIn,
    );

    expect(pack.repositories).toEqual({ api: 'new', web: 'w1' });
  });

  it('shares work-style notes only when both notes switches are on', () => {
    expect(consolidatePortableMemory([], [note], optedIn).notes).toEqual([]);
    expect(
      consolidatePortableMemory([], [note], { ...optedIn, portableNotes: true, profile: false })
        .notes,
    ).toEqual([]);

    const shared = consolidatePortableMemory([], [note], { ...optedIn, portableNotes: true });
    expect(shared.notes).toEqual([
      { kind: 'convention', statement: 'Amounts are always in USD', updated_at: note.updated_at },
    ]);
  });

  it('leaves out knowledge when codebase knowledge is off', () => {
    expect(
      consolidatePortableMemory([artifact({})], [], { ...optedIn, knowledge: false }).entries,
    ).toEqual([]);
  });

  it('redacts secrets in quotes and text', () => {
    const pack = consolidatePortableMemory(
      [artifact({ claims: [], body: 'export API_KEY=abc123secret' })],
      [],
      optedIn,
    );

    expect(pack.entries[0].text).toBe('export API_KEY=[REDACTED]');
  });
});

describe('renderPortableMarkdown', () => {
  it('fences excerpts longer than any backtick run and nests entry headings', () => {
    const pack = consolidatePortableMemory(
      [
        artifact({
          claims: [
            {
              statement: 'Docs',
              evidence: [{ repo: 'api', path: 'README.md', quote: 'use ```go' }],
            },
          ],
        }),
        artifact({
          id: 'p',
          slug: 'p',
          title: 'Deploy',
          category: 'procedures',
          claims: [],
          body: '## Steps\n1. Run',
        }),
      ],
      [],
      optedIn,
    );

    const markdown = renderPortableMarkdown(pack);

    expect(markdown).toContain('  - `api/README.md`\n    ````\n    use ```go\n    ````');
    expect(markdown).toContain('### Deploy');
    expect(markdown).toContain('#### Steps');
    expect(markdown).toContain('| api | `aaa111` |');
  });

  it('says when nothing is available', () => {
    expect(renderPortableMarkdown(consolidatePortableMemory([], [], optedIn))).toContain(
      'No confirmed memory is available yet.',
    );
  });
});

describe('loadPortableMemory', () => {
  const store = {
    currentKnowledgeArtifacts: async () => [artifact({})],
  } as unknown as LearningStore;
  const profile = { list: async () => [note] } as unknown as ProfileStore;

  it('refuses until the user opts in', async () => {
    await expect(
      loadPortableMemory({ store, profile, settings: DEFAULT_LEARNING_SETTINGS }),
    ).rejects.toMatchObject({ status: 409 });

    await expect(
      loadPortableMemory({ store, profile, settings: { ...optedIn, enabled: false } }),
    ).rejects.toMatchObject({ status: 409 });
  });

  it('builds from current knowledge once opted in', async () => {
    const pack = await loadPortableMemory({ store, profile, settings: optedIn });

    expect(pack.entries.map((entry) => entry.id)).toEqual(['k-auth']);
  });

  it('rejects unknown formats', () => {
    expect(readPortableFormat(null)).toBe('markdown');
    expect(readPortableFormat('json')).toBe('json');
    expect(() => readPortableFormat('yaml')).toThrow('format must be markdown or json');
  });
});
