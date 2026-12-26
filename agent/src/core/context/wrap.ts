import { outputScope } from './transfer.js';
import type { ToolResultOutput } from '@ai-sdk/provider-utils';
import type { ToolSet } from 'ai';

import { toolResultOutputText } from '../message.js';
import { presentToolOutput, recordTerminal, SPILL_CHARS, spillText } from './spill.js';
import type { ContextStore } from './store.js';
import { errorMessage } from '../errors.js';
import { isBoundedOutput } from '../tools/bounded.js';
import { isStreamingTool } from '../tools/streaming.js';

type Executable = {
  execute?: (args: unknown, options: unknown) => Promise<unknown> | unknown;
  toModelOutput?: (options: {
    toolCallId: string;
    input: unknown;
    output: unknown;
  }) => PromiseLike<ToolResultOutput> | ToolResultOutput;
};

/**
 * Wrap every tool execute so results longer than `limit` characters are
 * spilled to the context store before they enter the model transcript.
 * Tools without `execute` pass through.
 */
export function wrapToolOutputs(tools: ToolSet, store: ContextStore, limit = SPILL_CHARS): ToolSet {
  const wrapped: ToolSet = {};
  for (const [name, def] of Object.entries(tools)) {
    const execute = (def as Executable).execute;
    // Streaming tools bound their own output, and awaiting them would end the stream.
    if (typeof execute !== 'function' || isStreamingTool(def)) {
      wrapped[name] = def;
      continue;
    }

    const toModelOutput = (def as Executable).toModelOutput;
    if (typeof toModelOutput === 'function') {
      wrapped[name] = {
        ...(def as object),
        // Provider-defined converters such as MCP require their raw result.
        // Spill only after that converter has produced model-facing output.
        execute: async (args: unknown, options: unknown) => execute.call(def, args, options),
        toModelOutput: async (options: { toolCallId: string; input: unknown; output: unknown }) => {
          const output = await toModelOutput.call(def, options);
          const text = toolResultOutputText(output);
          try {
            await recordTerminal(store, name, options.input, text);
            const preview = await spillText(store, name, text, limit);

            return preview ? { type: 'text' as const, value: preview } : output;
          } catch (err) {
            const message = errorMessage(err);
            console.error(`› context: failed to spill ${name}: ${message}`);

            return output;
          }
        },
      } as unknown as ToolSet[string];
      continue;
    }

    wrapped[name] = {
      ...(def as object),
      execute: async (args: unknown, options: unknown) => {
        const result = await outputScope.run({ name, store, limit }, () => execute.call(def, args, options));

        if (isBoundedOutput(result)) return result;

        return presentToolOutput(store, name, args, result, limit);
      },
    } as ToolSet[string];
  }

  return wrapped;
}
