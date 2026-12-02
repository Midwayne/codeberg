import type { LanguageModel } from 'ai';
import { DEFAULT_PROFILE } from '../../providers/profiles.js';
import { createAutomaticEvaluationRuntime } from '../learning/evaluation/runtime.js';
import type { AgentOptions } from './options.js';

export function agentEvaluationRuntime(options: AgentOptions) {
  const contextWindow = options.profile?.contextWindow ?? DEFAULT_PROFILE.contextWindow;
  const effort = options.reasoning ?? 'provider-default';
  // Outside the app there is no Models setting: the chat model judges, never the subagent model.
  const judge = options.model;

  return createAutomaticEvaluationRuntime({
    configuration: async () => ({
      candidate: { key: 'chat', model: modelId(options.model), effort, contextWindow },
      judge: { key: 'judge', model: modelId(judge), effort, contextWindow },
    }),
    resolveModel: () => judge,
    search: (query, search, signal) => options.daemon.search(query, search, signal),
  });
}

function modelId(model: LanguageModel): string {
  return typeof model === 'string' ? model : `${model.provider}:${model.modelId}`;
}
