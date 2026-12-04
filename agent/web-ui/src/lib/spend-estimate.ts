import type { ModelPricing, UsageTotals } from '@agent/core/usage';

/** Standard GPT-6 Luna rates in USD per million tokens, used when a model has no prices of its own. */
export const DEFAULT_PRICING: ModelPricing & { model: string } = {
  model: 'GPT-6 Luna',
  input: 0.1,
  output: 0.5,
  cacheRead: 0.01,
};

export type SpendEstimate = { usd: number; estimated: boolean };

/** Real cost plus, per model, the tokens of its unpriced calls at the default rates. */
export function estimateSpend(models: readonly UsageTotals[]): SpendEstimate {
  let usd = 0;
  let estimated = false;

  for (const model of models) {
    usd += model.costUsd;

    // Unreported calls carry no tokens, so only reported unpriced calls can be estimated.
    const unpriced = model.unpricedRequests - model.unreportedRequests;
    const reported = model.requests - model.unreportedRequests;

    if (unpriced <= 0 || reported <= 0) continue;

    // Totals do not split one model's tokens by call, so take the unpriced calls' share.
    usd += (unpriced / reported) * defaultCost(model);
    estimated = true;
  }

  return { usd, estimated };
}

/** A model's tokens at the default rates; input totals already include cached input. */
function defaultCost(tokens: UsageTotals): number {
  const cached = tokens.cacheReadTokens;
  const uncached = Math.max(0, tokens.inputTokens - cached);

  const perMillion =
    uncached * DEFAULT_PRICING.input +
    cached * (DEFAULT_PRICING.cacheRead ?? DEFAULT_PRICING.input) +
    tokens.outputTokens * DEFAULT_PRICING.output;

  return perMillion / 1_000_000;
}

const usd = new Intl.NumberFormat(undefined, { style: 'currency', currency: 'USD' });

/** Dollars, with tiny amounts shown as a floor rather than a misleading $0.00. */
export function formatUsd(value: number) {
  return value > 0 && value < 0.01 ? `<${usd.format(0.01)}` : usd.format(value);
}

/** Dollars marked ≈ when any part was estimated at the default rates; a floor is already approximate. */
export function formatSpend({ usd: value, estimated }: SpendEstimate) {
  const floor = value > 0 && value < 0.01;

  return `${estimated && !floor ? '≈' : ''}${formatUsd(value)}`;
}
