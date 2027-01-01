import { jsonSchema, tool, ToolLoopAgent } from 'ai';

import { recordToolExecutions } from '../core/runs/tools.js';
import { demoModel } from '../providers/demo/model.js';

const grep = tool({
  inputSchema: jsonSchema<{ pattern: string }>({
    type: 'object',
    properties: { pattern: { type: 'string' } },
    required: ['pattern'],
  }),
  execute: async ({ pattern }) => ('chunk'.includes(pattern) ? 'fixture.ts:1:chunk' : ''),
});

export function demoAgent() {
  return new ToolLoopAgent({
    model: demoModel('agent'),
    tools: { grep },

    // The SDK otherwise writes raw provider errors to stderr.
    onError: () => undefined,
  });
}

/** Demo agent with recorded tool observations for production-protocol demo turns. */
export function demoProductionAgent() {
  return new ToolLoopAgent({
    model: demoModel('agent'),
    tools: recordToolExecutions({ grep }),

    // The SDK otherwise writes raw provider errors to stderr.
    onError: () => undefined,
  });
}
