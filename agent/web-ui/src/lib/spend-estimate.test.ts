import { expect, it } from 'vitest';
import type { UsageTotals } from '@agent/core/usage';

import { estimateSpend } from './spend-estimate';

const row = (overrides: Partial<UsageTotals>): UsageTotals => ({
  requests: 0, inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0,
  costUsd: 0, unpricedRequests: 0, unreportedRequests: 0, ...overrides,
});

it('keeps real cost when every call is priced', () => {
  expect(estimateSpend([row({ requests: 2, inputTokens: 1e6, costUsd: 3 })])).toEqual({ usd: 3, estimated: false });
});

it('prices an unpriced model at the default rates, counting cached input once', () => {
  const spend = estimateSpend([row({
    requests: 2, unpricedRequests: 2,
    inputTokens: 3_000_000, cacheReadTokens: 1_000_000, outputTokens: 1_000_000,
  })]);

  // 2M uncached input, 1M cached input, and 1M output at $0.10 / $0.01 / $0.50.
  expect(spend.usd).toBeCloseTo(0.2 + 0.01 + 0.5);
  expect(spend.estimated).toBe(true);
});

it('never re-prices tokens of priced models or calls that reported no tokens', () => {
  const spend = estimateSpend([
    row({ requests: 1, inputTokens: 10_000_000, costUsd: 3 }),
    row({ requests: 1, unpricedRequests: 1, unreportedRequests: 1 }),
  ]);

  expect(spend).toEqual({ usd: 3, estimated: false });
});

it('estimates only the unpriced share of a model priced part of the time', () => {
  const spend = estimateSpend([row({
    requests: 4, unpricedRequests: 2, costUsd: 1, inputTokens: 4_000_000, outputTokens: 2_000_000,
  })]);

  expect(spend.usd).toBeCloseTo(1 + 0.2 + 0.5);
  expect(spend.estimated).toBe(true);
});
