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

it('prices the unpriced share of tokens at the default rates', () => {
  const spend = estimateSpend(totals({
    requests: 4, unpricedRequests: 2, costUsd: 1,
    inputTokens: 4_000_000, outputTokens: 2_000_000, cacheReadTokens: 2_000_000,
  }));

  // Half the calls are unpriced: 2M input, 1M output, 1M cached input at $0.10 / $0.50 / $0.01.
  expect(spend.usd).toBeCloseTo(1 + 0.2 + 0.5 + 0.01);
  expect(spend.estimated).toBe(true);
});
