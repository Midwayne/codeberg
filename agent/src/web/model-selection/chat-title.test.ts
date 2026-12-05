import { MockLanguageModelV4 } from 'ai/test';
import { expect, it, vi } from 'vitest';

import { createChatTitler, titleEffort } from './chat-title.js';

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

function titler(model: MockLanguageModelV4, efforts: string[], resolved: string[] = []) {
  const settings = { current: async () => ({ models: [{ key: 'test:small', efforts }] }) };

  return createChatTitler(settings as never, (spec) => {
    resolved.push(spec);

    return model;
  });
}

const chat = { key: 'test:chat', model: 'test:chat', effort: 'high' as const, contextWindow: 8_000 };

it('retries with room to think when a model that lists no efforts runs out of tokens', async () => {
  const calls: { maxOutputTokens?: number }[] = [];
  const name = titler(thinkingModel(500, calls), ['provider-default']);

  const title = await name(question, { ...chat, key: 'test:small' }, new AbortController().signal);

  expect(title).toBe('Login page failure');
  expect(calls.map((call) => call.maxOutputTokens)).toEqual([64, 2_048]);
});

it('uses the Summaries model at its lowest effort, whatever effort Summaries uses', async () => {
  const calls: { reasoning?: unknown }[] = [];
  const resolved: string[] = [];
  const name = titler(thinkingModel(0, calls), ['provider-default', 'minimal', 'medium'], resolved);
  const summary = { key: 'test:small', model: 'test:small-model', effort: 'medium' as const, contextWindow: 8_000 };

  await name(question, { ...chat, summary }, new AbortController().signal);

  expect(resolved).toEqual(['test:small-model']);
  expect(calls[0]?.reasoning).toBe('minimal');
});

it('does not retry once the shared time limit has passed', async () => {
  const calls: { maxOutputTokens?: number }[] = [];
  const now = Date.now();
  const clock = vi.spyOn(Date, 'now').mockReturnValue(now);
  const model = thinkingModel(500, calls);
  const generate = model.doGenerate.bind(model);
  model.doGenerate = async (options) => {
    // The first attempt uses up the whole limit before stopping short.
    clock.mockReturnValue(now + 21_000);

    return generate(options);
  };

  const name = titler(model, ['provider-default']);
  await expect(name(question, { ...chat, key: 'test:small' }, new AbortController().signal)).rejects.toThrow('timed out');

  expect(calls).toHaveLength(1);
  clock.mockRestore();
});

it('picks the lowest listed effort, never the provider default when the model offers levels', () => {
  expect(titleEffort(['provider-default', 'minimal', 'low', 'high'])).toBe('minimal');
  expect(titleEffort(['provider-default', 'medium', 'high'])).toBe('medium');
  expect(titleEffort(['high', 'none'])).toBe('none');
  expect(titleEffort(['provider-default'])).toBe('provider-default');
  expect(titleEffort(undefined)).toBe('provider-default');
});
