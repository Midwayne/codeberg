import { dynamicTool, jsonSchema } from 'ai';
import { MockLanguageModelV4 } from 'ai/test';
import { expect, it, vi } from 'vitest';

import { createCodebaseStudyRuntime } from './runner.js';

function usage(output: number) {
  return { inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 }, outputTokens: { total: output, text: output, reasoning: 0 } };
}

it('explores with read-only tools until the budget is spent, then must write notes without tools', async () => {
  let step = 0;
  const model = new MockLanguageModelV4({ doGenerate: async () => {
    step++;
    if (step === 1) {
      return { content: [{ type: 'tool-call', toolCallId: 'read', toolName: 'read_file', input: JSON.stringify({ path: 'src/big.ts' }) }],
        finishReason: { unified: 'tool-calls', raw: undefined }, usage: usage(5000), warnings: [] };
    }

    return { content: [{ type: 'text', text: '## Map\n- src/big.ts — everything' }],
      finishReason: { unified: 'stop', raw: undefined }, usage: usage(300), warnings: [] };
  } });
  const read = vi.fn(async () => 'x'.repeat(50_000));
  const tools = { read_file: dynamicTool({ inputSchema: jsonSchema({ type: 'object' }), execute: read }) };

  const runtime = createCodebaseStudyRuntime({ model: async () => ({ model, spec: 'test:model' }), tools: async () => tools, budget: 1024 });
  const result = await runtime.study(new AbortController().signal);

  expect(result).toMatchObject({ notes: '## Map\n- src/big.ts — everything', files: ['src/big.ts'], outputTokens: 5300, model: 'test:model' });

  const final = model.doGenerateCalls[1]!;
  expect(final.toolChoice).toEqual({ type: 'none' });
  expect(JSON.stringify(final.prompt.at(-1))).toContain('Write your codebase notes now');
  expect(JSON.stringify(final.prompt).length).toBeLessThan(30_000);
});

it('fails clearly without a learning model', async () => {
  const runtime = createCodebaseStudyRuntime({ model: async () => undefined, tools: async () => ({}) });

  await expect(runtime.study(new AbortController().signal)).rejects.toThrow('learning model');
});

it('stops exploring and keeps the request inside a small learning-model window', async () => {
  let call = 0;
  const model = new MockLanguageModelV4({ doGenerate: async (options) => {
    const done = options.toolChoice?.type === 'none';
    call++;

    return done
      ? { content: [{ type: 'text', text: '## Map' }], finishReason: { unified: 'stop', raw: undefined }, usage: usage(10), warnings: [] }
      : { content: [{ type: 'tool-call', toolCallId: `r${call}`, toolName: 'read_file', input: JSON.stringify({ path: `f${call}.ts` }) }],
        finishReason: { unified: 'tool-calls', raw: undefined }, usage: usage(10), warnings: [] };
  } });
  const tools = { read_file: dynamicTool({ inputSchema: jsonSchema({ type: 'object' }), execute: async () => 'x'.repeat(8000) }) };

  const runtime = createCodebaseStudyRuntime({ model: async () => ({ model, spec: 'test:model', contextWindow: 16_000 }),
    tools: async () => tools, budget: 100_000 });
  const result = await runtime.study(new AbortController().signal);

  expect(result.notes).toBe('## Map');
  expect(model.doGenerateCalls.length).toBeLessThan(10);
  for (const call of model.doGenerateCalls) expect(JSON.stringify(call.prompt).length / 4).toBeLessThan(16_000);
});
