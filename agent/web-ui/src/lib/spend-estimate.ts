import type { ModelPricing, UsageTotals } from '@agent/core/usage';

/** Standard GPT-6 Luna rates in USD per million tokens, used when a model has no prices of its own. */
export const DEFAULT_PRICING: ModelPricing & { model: string } = {
  model: 'GPT-6 Luna',
  input: 0.1,
  output: 0.5,
  cacheRead: 0.01,
};

export type SpendEstimate = { usd: number; estimated: boolean };

/** Real cost plus, for calls without prices, their share of tokens at the default rates. */
export function estimateSpend(totals: UsageTotals): SpendEstimate {
  if (totals.unpricedRequests === 0 || totals.requests === 0) return { usd: totals.costUsd, estimated: false };

  // Totals do not split tokens by priced and unpriced calls, so take the unpriced calls' share.
  const share = totals.unpricedRequests / totals.requests;

  const perToken =
    totals.inputTokens * DEFAULT_PRICING.input +
    totals.outputTokens * DEFAULT_PRICING.output +
    totals.cacheReadTokens * (DEFAULT_PRICING.cacheRead ?? DEFAULT_PRICING.input);

  return { usd: totals.costUsd + (share * perToken) / 1_000_000, estimated: true };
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
