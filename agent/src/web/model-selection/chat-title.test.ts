import { MockLanguageModelV4 } from 'ai/test';
import { expect, it } from 'vitest';

import { createChatTitler } from './chat-title.js';

const question = [{ id: 'u', role: 'user' as const, parts: [{ type: 'text' as const, text: 'why does the login page fail' }] }];

/** Stops at the output limit while it has fewer than `needs` tokens, like a model that thinks first. */
function thinkingModel(needs: number, calls: { maxOutputTokens?: number; reasoning?: unknown }[]) {
  return new MockLanguageModelV4({
    doGenerate: async (options) => {
      calls.push({ maxOutputTokens: options.maxOutputTokens, reasoning: options.reasoning });
      const room = (options.maxOutputTokens ?? 0) >= needs;

      return {
        content: room ? [{ type: 'text', text: 'Login page failure' }] : [],
        finishReason: { unified: room ? 'stop' : 'length', raw: undefined },
        usage: {
          inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 },
          outputTokens: { total: 1, text: 1, reasoning: 0 },
        },
        warnings: [],
      };
    },
  });
}

function titler(model: MockLanguageModelV4, efforts: string[]) {
  const settings = { current: async () => ({ models: [{ key: 'test:small', efforts }] }) };

  return createChatTitler(settings as never, () => model);
}

const chat = { key: 'test:chat', model: 'test:chat', effort: 'high' as const, contextWindow: 8_000 };

it('retries with room to think when a model that lists no efforts runs out of tokens', async () => {
  const calls: { maxOutputTokens?: number }[] = [];
  const name = titler(thinkingModel(500, calls), ['provider-default']);

  const title = await name(question, { ...chat, key: 'test:small' }, new AbortController().signal);

  expect(title).toBe('Login page failure');
  expect(calls.map((call) => call.maxOutputTokens)).toEqual([64, 2_048]);
});

it('uses the Summaries model at the effort chosen for it', async () => {
  const calls: { reasoning?: unknown }[] = [];
  const name = titler(thinkingModel(0, calls), ['provider-default', 'minimal', 'medium']);
  const summary = { key: 'test:small', model: 'test:small', effort: 'medium' as const, contextWindow: 8_000 };

  await name(question, { ...chat, summary }, new AbortController().signal);

  expect(calls[0]?.reasoning).toBe('medium');
});
