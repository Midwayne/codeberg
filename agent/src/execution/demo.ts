import { jsonSchema, tool, ToolLoopAgent } from 'ai';
import { demoModel } from '../providers/demo/model.js';

const grep = tool({
  inputSchema: jsonSchema<{ pattern: string }>({
    type: 'object',
    properties: { pattern: { type: 'string' } },
    required: ['pattern'],
  }),
  execute: async ({ pattern }) => 'chunk'.includes(pattern) ? 'fixture.ts:1:chunk' : '',
});

export function demoAgent() {
  return new ToolLoopAgent({
    model: demoModel('agent'),
    tools: { grep },

    // The SDK otherwise writes raw provider errors to stderr.
    onError: () => undefined,
  });
}
