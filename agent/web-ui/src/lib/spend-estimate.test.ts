import { expect, it } from 'vitest';
import type { UsageTotals } from '@agent/core/usage';

import { estimateSpend } from './spend-estimate';

const totals = (overrides: Partial<UsageTotals>): UsageTotals => ({
  requests: 0, inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0,
  costUsd: 0, unpricedRequests: 0, unreportedRequests: 0, ...overrides,
});

it('keeps real cost when every call is priced', () => {
  expect(estimateSpend(totals({ requests: 2, inputTokens: 1e6, costUsd: 3 }))).toEqual({ usd: 3, estimated: false });
});

it('prices only the tokens of unpriced calls at the default rates, counting cached input once', () => {
  const spend = estimateSpend(totals({
    requests: 3, costUsd: 3, unpricedRequests: 1, unreportedRequests: 1,
    inputTokens: 13_000_000, outputTokens: 2_000_000,
    unpricedInputTokens: 3_000_000, unpricedCacheReadTokens: 1_000_000, unpricedOutputTokens: 1_000_000,
  }));

  // 2M uncached input, 1M cached input, and 1M output at $0.10 / $0.01 / $0.50, on top of the real $3.
  expect(spend.usd).toBeCloseTo(3 + 0.2 + 0.01 + 0.5);
  expect(spend.estimated).toBe(true);
});

it('marks spend as estimated when unpriced calls reported no tokens to price', () => {
  expect(estimateSpend(totals({ requests: 1, unpricedRequests: 1, unreportedRequests: 1 })))
    .toEqual({ usd: 0, estimated: true });
});
