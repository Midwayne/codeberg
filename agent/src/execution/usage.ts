import { AsyncLocalStorage } from 'node:async_hooks';

import type { BrowserUsage } from '../core/browser/protocol.js';
import type { DecisionModel, DecisionResult } from '../core/decisions/types.js';
import type { ModelPricing } from '../core/usage.js';
import { estimateCost } from '../web/usage/cost.js';
import type { StepUsageEvent } from './stream.js';
import type { StartCommand, UsageMetric } from './types.js';

export type UsageReporter = (metric: UsageMetric) => Promise<void>;

export const turnUsage = new AsyncLocalStorage<UsageReporter>();

interface ProviderUsageShape {
  inputTokens?: { total?: number; cacheRead?: number; cacheWrite?: number };
  outputTokens?: { total?: number };
}

function safeTokenCount(value: number | undefined): number | null {
  return Number.isSafeInteger(value) && Number(value) >= 0 ? value! : null;
}

/** Converts provider token counts and optional rates into a wire UsageMetric. */
export function buildUsageMetric(
  model: string,
  key: string | undefined,
  kind: UsageMetric['kind'],
  usage: ProviderUsageShape,
  rates?: ModelPricing,
): UsageMetric {
  const tokens = {
    inputTokens: safeTokenCount(usage.inputTokens?.total),
    outputTokens: safeTokenCount(usage.outputTokens?.total),
    cacheReadTokens: safeTokenCount(usage.inputTokens?.cacheRead),
    cacheWriteTokens: safeTokenCount(usage.inputTokens?.cacheWrite),
  };

  return {
    model,
    ...(key ? { key } : {}),
    kind,
    ...tokens,
    costUsd: estimateCost(tokens, rates),
  };
}

/** Builds an onStepEnd callback that emits per-step usage metrics. */
export function createStepUsageReporter(
  command: StartCommand,
  onUsage: UsageReporter,
): (step: StepUsageEvent) => Promise<void> {
  return async (step) => {
    const model = command.selection?.model ?? `${step.model.provider}:${step.model.modelId}`;
    const tokens = {
      inputTokens: safeTokenCount(step.usage.inputTokens),
      outputTokens: safeTokenCount(step.usage.outputTokens),
      cacheReadTokens: safeTokenCount(step.usage.inputTokenDetails.cacheReadTokens),
      cacheWriteTokens: safeTokenCount(step.usage.inputTokenDetails.cacheWriteTokens),
    };

    await onUsage({
      model,
      ...(command.selection?.key ? { key: command.selection.key } : {}),
      kind: 'chat',
      ...tokens,
      costUsd: estimateCost(tokens, command.selection?.pricing),
    });
  };
}

/** Routes decision model usage into the active turn's AsyncLocalStorage sink. */
export async function emitDecisionUsage(model: DecisionModel, usage: DecisionResult['usage']): Promise<void> {
  const sink = turnUsage.getStore();
  if (!sink || !usage) return;

  await sink({
    model: `${model.provider}:${model.model}`,
    key: model.key,
    kind: 'decisions',
    inputTokens: safeTokenCount(usage.input_tokens),
    outputTokens: safeTokenCount(usage.output_tokens),
    cacheReadTokens: safeTokenCount(usage.input_tokens_details?.cached_tokens),
    cacheWriteTokens: safeTokenCount(usage.input_tokens_details?.cache_write_tokens),
    costUsd: null,
  });
}

/** Routes browser tool usage into the active turn's AsyncLocalStorage sink. */
export async function emitBrowserUsage(model: string, usage: BrowserUsage): Promise<void> {
  const sink = turnUsage.getStore();
  if (!sink) return;

  await sink({
    model,
    kind: 'browser',
    inputTokens: safeTokenCount(usage.inputTokens),
    outputTokens: safeTokenCount(usage.outputTokens),
    cacheReadTokens: safeTokenCount(usage.cacheReadTokens),
    cacheWriteTokens: safeTokenCount(usage.cacheWriteTokens),
    costUsd: null,
  });
}
