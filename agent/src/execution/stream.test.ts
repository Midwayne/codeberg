import { ToolLoopAgent } from 'ai';
import { MockLanguageModelV4 } from 'ai/test';
import { expect, it } from 'vitest';
import { streamTurn } from './stream.js';

it('stops provider generation if the downstream event sink fails mid-turn', async () => {
  let provider: AbortSignal | undefined;
  const model = new MockLanguageModelV4({
    doStream: async ({ abortSignal }) => {
      provider = abortSignal;

      return {
        stream: new ReadableStream({
          start(controller) {
            controller.enqueue({ type: 'stream-start', warnings: [] });
            controller.enqueue({ type: 'text-start', id: 'answer' });
            controller.enqueue({ type: 'text-delta', id: 'answer', delta: 'partial' });
          },
        }),
      };
    },
  });

  const signal = new AbortController().signal;
  const turn = streamTurn(
    new ToolLoopAgent({ model }),
    [{ id: '1', role: 'user', parts: [{ type: 'text', text: 'test' }] }],
    signal,
    async (chunk) => {
      if (chunk.type === 'text-delta') throw new Error('output_closed');
    },
  );

  await expect(turn).rejects.toThrow('output_closed');
  expect(provider?.aborted).toBe(true);
  expect(signal.aborted).toBe(false);
});
