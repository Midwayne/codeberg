import { DEFAULT_LEARNING_SETTINGS, type LearningSettings } from '../preferences.js';
import type { ProfileNote } from '../profile/types.js';
import type { KnowledgeArtifact } from '../types.js';

export const optedIn: LearningSettings = { ...DEFAULT_LEARNING_SETTINGS, portable: true };

export function artifact(overrides: Partial<KnowledgeArtifact> = {}): KnowledgeArtifact {
  return {
    id: 'k-orders',
    title: 'Order status',
    category: 'concepts',
    slug: 'order-status',
    created_at: '2026-01-01T00:00:00.000Z',
    updated_at: '2026-01-02T00:00:00.000Z',
    last_verified_at: '2026-01-02T00:00:00.000Z',
    repositories: ['api'],
    source_interactions: ['i-1'],
    source_commits: { api: 'aaa111' },
    claims: [
      {
        statement: 'orders.status is shipped once the carrier accepts the parcel',
        evidence: [
          { repo: 'api', path: 'orders/status.go', quote: "case 'shipped': // carrier accepted" },
        ],
      },
    ],
    confidence: 'high',
    status: 'active',
    body: '## Definition\norders.status is shipped once the carrier accepts the parcel',
    ...overrides,
  };
}

export const note: ProfileNote = {
  id: 'profile-usd',
  kind: 'convention',
  statement: 'Amounts are always in USD',
  evidence: 'remember that amounts are always in USD',
  source_interactions: [],
  created_at: '2026-01-01T00:00:00.000Z',
  updated_at: '2026-01-03T00:00:00.000Z',
};

/** A learning-model reply that only names identifiers present in {@link artifact}. */
export const rewriteContent = {
  kind: 'data',
  title: 'Order status',
  summary: 'An order becomes shipped when the carrier accepts the parcel.',
  facts: ['orders.status is shipped once the carrier accepts the parcel.'],
  fields: [
    { name: 'orders.status', meaning: 'Fulfilment state; shipped means the carrier has it.' },
  ],
  steps: [],
  examples: [
    {
      description: 'Find shipped orders',
      text: "SELECT id FROM orders WHERE orders.status = 'shipped'",
    },
  ],
  caveats: [],
};

export const rewriteReply = JSON.stringify(rewriteContent);

/** A backfill reply with one grounded entry per finding in the prompt, minus `omit`. */
export function batchReply(prompt: string, omit: string[] = []): string {
  const { findings } = JSON.parse(prompt) as { findings: { id: string }[] };

  return JSON.stringify({
    entries: findings
      .filter(({ id }) => !omit.includes(id))
      .map(({ id }) => ({ id, ...rewriteContent })),
  });
}
