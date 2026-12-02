import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';

import type { UIMessage } from 'ai';
import { afterEach, expect, it, vi } from 'vitest';

import type { Prompt } from '../../types.js';
import { DEFAULT_LEARNING_SETTINGS, type LearningSettings } from '../preferences.js';
import { DurableJobQueue } from '../queue.js';
import { LearningStore } from '../store.js';
import { KnowledgeWorker } from '../worker.js';
import type { AttemptRecord, KnowledgeArtifact } from '../types.js';
import { saveInlinePortable } from './inline.js';
import { PortableStore } from './store.js';

const roots: string[] = [];

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
});

// Procedures and work-style notes have their own calls; this counts the extraction call only.
const base: LearningSettings = {
  ...DEFAULT_LEARNING_SETTINGS,
  profile: false,
  categories: { ...DEFAULT_LEARNING_SETTINGS.categories, procedures: false },
};

async function solvedInteraction() {
  const root = await mkdtemp(join(tmpdir(), 'portable-inline-'));
  roots.push(root);

  const repo = join(root, 'shop');
  await mkdir(join(repo, 'src'), { recursive: true });
  await writeFile(
    join(repo, 'src/orders.ts'),
    "export const SHIPPED = 'shipped'; // orders.status",
  );

  const store = new LearningStore(join(root, 'learning'), async () => [
    { path: repo, commit: 'c1' },
  ]);
  await store.recordSession('conversation-1', [
    {
      id: 'u1',
      role: 'user',
      parts: [{ type: 'text', text: 'What does orders.status shipped mean?' }],
    },
    {
      id: 'a1',
      role: 'assistant',
      parts: [
        {
          type: 'dynamic-tool',
          toolCallId: 'tool-1',
          toolName: 'read_file',
          state: 'output-available',
          input: { path: 'src/orders.ts' },
          output: { path: 'src/orders.ts', body: "export const SHIPPED = 'shipped';" },
        },
        {
          type: 'text',
          text: 'orders.status is shipped once the carrier has it [src/orders.ts:1].',
        },
      ],
    },
  ] as UIMessage[]);

  const attempt = (await store.attempts())[0];
  await store.recordFeedback({ attemptId: attempt.attempt_id, rating: 3, label: 'solved' });

  return { store, attempt, repoName: basename(repo) };
}

function extractionReply(repoName: string): string {
  return JSON.stringify({
    action: 'upsert',
    category: 'concepts',
    slug: 'order-shipped',
    title: 'Shipped orders',
    confidence: 'high',
    status: 'active',
    claims: [
      {
        statement: 'orders.status uses shipped for shipped orders.',
        evidence: [
          { repo: repoName, path: 'src/orders.ts', quote: "export const SHIPPED = 'shipped';" },
        ],
      },
    ],
    portable: {
      kind: 'data',
      title: 'Shipped orders',
      summary: 'orders.status is shipped once the carrier has the parcel.',
      fields: [{ name: 'orders.status', meaning: 'shipped means the carrier has it' }],
    },
  });
}

async function extract(settings: LearningSettings) {
  const { store, attempt, repoName } = await solvedInteraction();
  const generate = vi.fn(async (_prompt: Prompt) => extractionReply(repoName));
  const queue = new DurableJobQueue(store.root);
  const worker = new KnowledgeWorker(store, queue, { generate }, undefined, () => settings);

  await queue.enqueueKnowledge(attempt.interaction_id);
  await worker.runUntilIdle();

  return { generate, files: new PortableStore(store.root), store };
}

it('saves the portable form from the extraction call itself, with no extra model call', async () => {
  const { generate, files, store } = await extract({ ...base, portable: true });

  expect(generate).toHaveBeenCalledTimes(1);
  expect(generate.mock.calls[0]![0].system).toContain('"portable"');

  const [entry] = await files.list();
  const [finding] = await store.knowledgeArtifacts();
  expect(entry).toMatchObject({ kind: 'data', source: { artifact_id: finding!.id } });
  expect(await readFile(files.markdownPath, 'utf8')).toContain(
    '| `orders.status` | shipped means the carrier has it |',
  );
});

it('asks for no portable form while sharing is off', async () => {
  const { generate, files, store } = await extract(base);

  expect(generate).toHaveBeenCalledTimes(1);
  expect(generate.mock.calls[0]![0].system).not.toContain('"portable"');
  expect(await store.knowledgeArtifacts()).toHaveLength(1);
  expect(await files.list()).toEqual([]);
});

it('accepts portable names found only in a claim evidence quote', async () => {
  const root = await mkdtemp(join(tmpdir(), 'portable-inline-quote-'));
  roots.push(root);
  const files = new PortableStore(root);
  const finding = {
    id: 'k-1',
    title: 'Status codes',
    category: 'concepts',
    slug: 'status-codes',
    created_at: '2026-01-01',
    updated_at: '2026-01-01',
    last_verified_at: '2026-01-01',
    repositories: [],
    source_interactions: [],
    source_commits: {},
    claims: [
      {
        statement: 'Orders carry a status code.',
        evidence: [{ repo: 'r', path: 'p', quote: 'orders.status_code' }],
      },
    ],
    confidence: 'high',
    status: 'active',
    body: 'Orders carry a status code.',
  } as KnowledgeArtifact;

  const saved = await saveInlinePortable(files, finding, {
    portable: {
      title: 'Status codes',
      fields: [{ name: 'orders.status_code', meaning: 'numeric status' }],
    },
    final: { user_query: 'codes?', answer: 'They have codes.' } as AttemptRecord,
    observations: [],
  });

  expect(saved).toBe(true);
});
