import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { LearningStore } from '../store.js';
import * as events from './events.js';

it('groups a batch without revisiting each attempt per request and keeps feedback in log order', async () => {
  const root = await mkdtemp(join(tmpdir(), 'history-batch-'));
  const store = new LearningStore(root, async () => []);

  try {
    const [answer] = await store.recordSession('chat', [
      { id: 'u', role: 'user', parts: [{ type: 'text', text: 'Question' }] },
      { id: 'a', role: 'assistant', parts: [{ type: 'text', text: 'Answer' }] },
    ]);
    const attemptId = answer!.attempt_id;
    const first = await store.recordFeedback({ attemptId, rating: 3, label: 'solved' });
    const next = await store.recordFeedback({ attemptId, rating: 0, label: 'not_useful' });
    const [attempt, rating, revision] = await store.events();
    if (attempt?.type !== 'attempt_recorded') throw new Error('missing attempt');

    const id = answer!.interaction_id;
    const readId = vi.fn(() => id);
    Object.defineProperty(attempt.attempt, 'interaction_id', { get: readId });

    // Imported logs may repeat attempts, or put a rating before its attempt.
    const other = { ...attempt, attempt: { ...answer!, interaction_id: 'other' } };
    vi.spyOn(events, 'readEvents').mockResolvedValueOnce([rating!, attempt, other, attempt, revision!]);

    const result = await store.interactions(['other', id, 'missing', id, 'another']);

    expect(readId.mock.calls.length).toBeLessThanOrEqual(2);
    expect([...result.keys()]).toEqual(['other', id, 'missing', 'another']);
    expect(result.get(id)).toEqual({ attempts: [answer, answer], feedback: [first, next] });
    expect(result.get('other')).toEqual({ attempts: [other.attempt], feedback: [first, next] });
    expect(result.get('missing')).toEqual({ attempts: [], feedback: [] });
  } finally {
    vi.restoreAllMocks();
    await rm(root, { recursive: true, force: true });
  }
});
