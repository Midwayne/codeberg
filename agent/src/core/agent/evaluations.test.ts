import type { LanguageModel } from 'ai';
import { expect, it } from 'vitest';

import { DaemonClient } from '../client.js';
import { agentEvaluationRuntime } from './evaluations.js';

const named = (provider: string, modelId: string) => ({ provider, modelId }) as unknown as LanguageModel;
const daemon = new DaemonClient('http://127.0.0.1:1');

it('judges evaluations outside the app with the chat model, not the cheaper subagent model', async () => {
  const runtime = agentEvaluationRuntime({ model: named('openai', 'chat'), subagentModel: named('openai', 'cheap'), daemon });

  expect((await runtime.configuration())?.judge?.model).toBe('openai:chat');
});
