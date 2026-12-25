import { transfer } from '../context/transfer.js';
import { dynamicTool, jsonSchema, type ToolSet } from 'ai';

import type { DaemonClient } from '../client.js';
import { daemonToolError } from './daemon-error.js';
import type { ToolSource } from './source.js';
import type { ToolSpec } from '../types.js';

/** Daemon tools bridged elsewhere — omit to avoid duplicate/conflicting schemas. */
const HIDDEN_DAEMON_TOOLS = new Set(['search']);

interface DaemonToolSourceOptions {
  daemon: DaemonClient;
  /** Reuse the catalogue already fetched for capability-based registration. */
  specs?: readonly ToolSpec[];
  /** Called after each daemon tool executes with its raw result. */
  onToolResult?: (toolName: string, output: unknown) => void;
}

/**
 * Every tool the daemon advertises over `/tools`, bridged to ai-sdk dynamic
 * tools. The daemon owns the catalogue and the execution; this adapter only maps
 * its schema and forwards calls — so the daemon can add tools without any agent
 * change.
 */
export function daemonToolSource(opts: DaemonToolSourceOptions): ToolSource {
  return {
    name: 'daemon',
    tools: async (): Promise<ToolSet> => {
      const set: ToolSet = {};
      for (const spec of opts.specs ?? await opts.daemon.listTools()) {
        if (HIDDEN_DAEMON_TOOLS.has(spec.name)) {
          continue;
        }

        set[spec.name] = dynamicTool({
          description: spec.description,
          inputSchema: jsonSchema(spec.schema),
          execute: async (args, options) => {
            try {
              if (opts.daemon.spillNames?.has(spec.name)) {
                const response = await transfer(spec.name, (budget) =>
                  opts.daemon.budgeted(spec.name, args, budget, options.abortSignal));
                opts.onToolResult?.(spec.name, response.spill?.evidence ?? response.result);

                return response.result;
              }

              const result = await opts.daemon.callTool(spec.name, args as Record<string, unknown>,
                ...(options.abortSignal ? [options.abortSignal] as const : []));

              opts.onToolResult?.(spec.name, result);

              return result;
            } catch (error) {
              options.abortSignal?.throwIfAborted();

              return daemonToolError(error);
            }
          },
        });
      }

      return set;
    },
  };
}
