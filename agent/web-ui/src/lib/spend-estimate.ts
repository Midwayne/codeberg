import type { ModelPricing, UsageTotals } from '@agent/core/usage';

/** Standard GPT-6 Luna rates in USD per million tokens, used when a model has no prices of its own. */
export const DEFAULT_PRICING: ModelPricing & { model: string } = {
  model: 'GPT-6 Luna',
  input: 0.1,
  output: 0.5,
  cacheRead: 0.01,
};

export type SpendEstimate = { usd: number; estimated: boolean };

/** Real cost plus the tokens of unpriced calls at the default rates; estimated whenever any call had no price. */
export function estimateSpend(totals: UsageTotals): SpendEstimate {
  const input = totals.unpricedInputTokens ?? 0;
  const output = totals.unpricedOutputTokens ?? 0;
  const cached = totals.unpricedCacheReadTokens ?? 0;

  // Unpriced calls without usage reports add nothing here, but still make the figure approximate.
  if (input + output === 0) return { usd: totals.costUsd, estimated: totals.unpricedRequests > 0 };

  // Input totals already include cached input, so price that part once, at the cached rate.
  const perMillion =
    Math.max(0, input - cached) * DEFAULT_PRICING.input +
    cached * (DEFAULT_PRICING.cacheRead ?? DEFAULT_PRICING.input) +
    output * DEFAULT_PRICING.output;

  return { usd: totals.costUsd + perMillion / 1_000_000, estimated: true };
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
