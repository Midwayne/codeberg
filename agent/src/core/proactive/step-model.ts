import { wrapLanguageModel } from 'ai';
import type { LanguageModelV4, LanguageModelV4StreamPart } from '@ai-sdk/provider';

import { backgroundContext, type BackgroundContext } from '../background/context.js';
import { noteStepOutput } from './usage.js';

/** Characters per output token, for the running estimate while a step streams. */
const CHARS_PER_TOKEN = 4;

/**
 * Records the main agent's step while it is generated, so a sleep called in that
 * step counts its output against the proactive budget. Generated steps report
 * real usage; streamed ones are estimated from their deltas until `finish`
 * reports usage. Outside a background context the model is returned as is.
 */
export function stepUsageModel(model: LanguageModelV4): LanguageModelV4 {
  return wrapLanguageModel({ model, middleware: {
    specificationVersion: 'v4',
    wrapGenerate: async ({ doGenerate }) => {
      const result = await doGenerate();

      noteStepOutput(result.usage.outputTokens.total ?? 0);

      return result;
    },
    wrapStream: async ({ doStream }) => {
      const context = backgroundContext.getStore();
      const result = await doStream();
      if (!context) return result;

      return { ...result, stream: result.stream.pipeThrough(countOutput(context)) };
    },
  } });
}

/** Passes the stream through while keeping the step's output count current. */
function countOutput(context: BackgroundContext) {
  let chars = 0;

  return new TransformStream<LanguageModelV4StreamPart, LanguageModelV4StreamPart>({
    transform(part, controller) {
      const added = outputChars(part);

      if (added) {
        chars += added;
        backgroundContext.run(context, () => noteStepOutput(Math.ceil(chars / CHARS_PER_TOKEN)));
      }

      if (part.type === 'finish') {
        const reported = part.usage.outputTokens.total;

        if (reported !== undefined) backgroundContext.run(context, () => noteStepOutput(reported));
      }

      controller.enqueue(part);
    },
  });
}

function outputChars(part: LanguageModelV4StreamPart): number {
  switch (part.type) {
    case 'text-delta':
    case 'reasoning-delta':
    case 'tool-input-delta':
      return part.delta.length;
    default:
      return 0;
  }
}
