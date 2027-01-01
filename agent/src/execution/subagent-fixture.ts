import { ToolLoopAgent } from 'ai';
import { ContextStore } from '../core/context/store.js';
import { SUBAGENT_TOOL } from '../core/subagents/names.js';
import { subagentTools } from '../core/subagents/tool.js';
import { generateMock } from '../core/test-models.js';
import { serve } from './serve.js';
import { demoModel } from '../providers/demo/model.js';
import { DEFAULT_PROFILE } from '../providers/profiles.js';

function coordinator(prompt: string) {
  const tools = subagentTools(
    { model: demoModel('explorer'), profile: DEFAULT_PROFILE },
    {},
    ContextStore.open('context'),
  );

  const model = generateMock(async (options) => {
    const answer = await demoModel('coordinator', 0).doGenerate(options);
    if (options.prompt.at(-1)?.role === 'tool') return answer;

    return {
      ...answer,
      content: [{
        type: 'tool-call',
        toolCallId: 'delegate',
        toolName: SUBAGENT_TOOL,
        input: JSON.stringify({ tasks: [{ description: 'Explore fixture', prompt }] }),
      }],
      finishReason: { unified: 'tool-calls', raw: 'tool-calls' },
    };
  });

  return new ToolLoopAgent({ model, tools });
}

serve(coordinator);
