import { simulateReadableStream } from 'ai';
import { MockLanguageModelV4 } from 'ai/test';
import type { LanguageModelV4StreamPart } from '@ai-sdk/provider';
import { expect, it } from 'vitest';

import { backgroundContext, type BackgroundContext } from '../background/context.js';
import { stepUsageModel } from './step-model.js';

const usage = (output: number) => ({
  inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 },
  outputTokens: { total: output, text: output, reasoning: 0 },
});

it('estimates a streamed step as it arrives, then takes its reported usage', async () => {
  const context = { chatId: 'chat', sourceRunId: 'turn', sleeping: false } as BackgroundContext;
  const seen: (number | undefined)[] = [];

  const chunks: LanguageModelV4StreamPart[] = [
    { type: 'text-start', id: 't' },
    { type: 'text-delta', id: 't', delta: 'x'.repeat(400) },
    { type: 'text-end', id: 't' },
    { type: 'finish', finishReason: { unified: 'stop', raw: undefined }, usage: usage(120) },
  ];
  const model = stepUsageModel(new MockLanguageModelV4({
    doStream: async () => ({ stream: simulateReadableStream({ chunks }) }),
  }));

  await backgroundContext.run(context, async () => {
    const { stream } = await model.doStream({ prompt: [] });
    const reader = stream.getReader();

    while (!(await reader.read()).done) seen.push(context.stepTokens);
  });

  expect(seen).toContain(100);
  expect(context.stepTokens).toBe(120);
});
