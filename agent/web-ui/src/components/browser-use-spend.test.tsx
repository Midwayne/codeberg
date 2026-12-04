import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import type { UsageTotals } from '@agent/core/usage';

import { BrowserUseSpendView } from './browser-use-spend';

const week = (overrides: Partial<UsageTotals>) => ({ days: 7, totals: {
  requests: 0, inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0,
  costUsd: 0, unpricedRequests: 0, unreportedRequests: 0, ...overrides,
} });

it('counts browser tasks and estimates unpriced ones at the default rates', () => {
  const html = renderToStaticMarkup(<BrowserUseSpendView spend={week({ requests: 2, inputTokens: 2_000_000,
    unpricedRequests: 2, unpricedInputTokens: 2_000_000, unpricedOutputTokens: 0 })} />);

  expect(html).toContain('≈$0.20');
  expect(html).toContain('2 tasks');
  expect(html).toContain('about ≈$0.86 a month');
});

it('reads as no spend before any browser task, and as unavailable when usage cannot load', () => {
  expect(renderToStaticMarkup(<BrowserUseSpendView spend={week({})} />)).toContain('No browser tasks');
  expect(renderToStaticMarkup(<BrowserUseSpendView spend={null} />)).toContain('unavailable');
});
