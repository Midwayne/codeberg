import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { DEFAULT_LEARNING_SETTINGS } from '@agent/core/learning/preferences';
import type { UsageTotals } from '@agent/core/usage';

import { LearningCostView } from './learning-cost';

const totals = (overrides: Partial<UsageTotals>): UsageTotals => ({
  requests: 0, inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0,
  costUsd: 0, unpricedRequests: 0, unreportedRequests: 0, ...overrides,
});

describe('LearningCostView', () => {
  it('meters the current settings and marks which features run', () => {
    const html = renderToStaticMarkup(
      <LearningCostView settings={{ ...DEFAULT_LEARNING_SETTINGS, enabled: false }} spend={totals({})} />,
    );

    expect(html).toMatch(/role="meter"[^>]*aria-valuenow="0"/);
    expect(html).not.toContain('data-on="true"');
  });

  it('shows real spend and a monthly pace when calls are priced', () => {
    const html = renderToStaticMarkup(
      <LearningCostView settings={DEFAULT_LEARNING_SETTINGS} spend={totals({ requests: 14, costUsd: 0.7 })} />,
    );

    expect(html).toContain('$0.70');
    expect(html).toContain('$3.00');
  });

  it('falls back to tokens when the learning model has no prices', () => {
    const html = renderToStaticMarkup(
      <LearningCostView
        settings={DEFAULT_LEARNING_SETTINGS}
        spend={totals({ requests: 3, inputTokens: 9000, outputTokens: 3000, unpricedRequests: 3 })}
      />,
    );

    expect(html).toContain('12K tokens');
    expect(html).not.toContain('$0.00');
  });
});
