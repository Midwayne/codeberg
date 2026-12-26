import type { ModelMessage } from 'ai';
import { expect, it } from 'vitest';
import { tmpdir } from 'node:os';
import { prefixHashes } from './message-fingerprint.js';
import { recentHistoryStart } from './history-recent.js';
import { totalTokens } from './history-tokens.js';
import { HistoryIndex } from './history-native.js';

it.skipIf(!process.env.CODEBERG_AGENT_WORKER)('keeps whole exchanges after appends, edits, truncation and budget changes', async () => {
  const index = new HistoryIndex(tmpdir());
  const messages: ModelMessage[] = Array.from({ length: 80 }, (_, i) =>
    i % 3 === 0 ? { role: 'user', content: 'user' } : { role: 'assistant', content: 'x'.repeat(i * 4) });
  for (const budget of [5000, 1200, 400, 20]) {
    const plan = await index.plan(messages, prefixHashes(messages), { budget }, 'policy');
    expect(plan).toEqual({ total: totalTokens(messages), split: recentHistoryStart(messages, budget) });
    messages.splice(65, 2, { role: 'user', content: String(budget) });
    messages.push({ role: 'assistant', content: 'new' });
  }
});

it.skipIf(!process.env.AGENT_REPLAY || !process.env.CODEBERG_AGENT_WORKER)(
  'compares history selection after fingerprinting on a growing transcript', async () => {
    const index = new HistoryIndex(tmpdir());
    const messages: ModelMessage[] = Array.from({ length: 256 }, (_, i) => i % 8 === 0
      ? { role: 'user', content: 'Question' }
      : { role: 'tool', content: [{ type: 'tool-result', toolCallId: String(i), toolName: 'test',
        output: { type: 'json', value: { body: 'x'.repeat(4096) } } }] });
    const budget = 200000;
    for (let trial = 0; trial < 6; trial++) {
      let legacy = 0;
      let native = 0;
      for (let i = 0; i < 25; i++) {
        const prompt = [...messages, { role: 'user' as const, content: String(i) }];
        const hashes = prefixHashes(prompt);
        const start = performance.now();
        const reference = { total: totalTokens(prompt), split: recentHistoryStart(prompt, budget) };
        const mid = performance.now();
        const plan = await index.plan(prompt, hashes, { budget }, 'policy');
        native += performance.now() - mid;
        legacy += mid - start;
        expect(plan).toEqual(reference);
      }
      if (trial) console.log('history', Math.round(legacy), Math.round(native));
    }
  }, 60000);
