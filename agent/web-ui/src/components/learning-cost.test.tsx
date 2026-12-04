import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { DEFAULT_LEARNING_SETTINGS } from '@agent/core/learning/preferences';
import type { UsageTotals } from '@agent/core/usage';

import { paceDays } from '../lib/activity-spend';
import { LearningCostView } from './learning-cost';

/** A week of learning usage, as the card receives it. */
const totals = (overrides: Partial<UsageTotals>) => {
  const row: UsageTotals = {
    requests: 0, inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0,
    costUsd: 0, unpricedRequests: 0, unreportedRequests: 0, ...overrides,
  };

  return { totals: row, days: 7 };
};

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

  it('estimates unpriced calls at standard GPT-6 Luna rates and says so', () => {
    const html = renderToStaticMarkup(
      <LearningCostView
        settings={DEFAULT_LEARNING_SETTINGS}
        spend={totals({ requests: 3, inputTokens: 2_000_000, outputTokens: 1_000_000, unpricedRequests: 3,
          unpricedInputTokens: 2_000_000, unpricedOutputTokens: 1_000_000 })}
      />,
    );

    expect(html).toContain('≈$0.70');
    expect(html).toContain('GPT-6 Luna');
  });

  it('projects the month from the days that have passed', () => {
    const spend = { ...totals({ requests: 14, costUsd: 0.7 }), days: 3.5 };
    const html = renderToStaticMarkup(<LearningCostView settings={DEFAULT_LEARNING_SETTINGS} spend={spend} />);

    expect(html).toContain('about $6.00 a month');
  });

  it('shows a floor instead of $0.00 for tiny estimated spend', () => {
    const html = renderToStaticMarkup(
      <LearningCostView
        settings={DEFAULT_LEARNING_SETTINGS}
        spend={totals({ requests: 1, inputTokens: 9000, outputTokens: 3000, unpricedRequests: 1,
          unpricedInputTokens: 9000, unpricedOutputTokens: 3000 })}
      />,
    );

    expect(html).toContain('>&lt;$0.01<');
  });

  it('says when calls reported no usage, so the figure is not read as exact', () => {
    const html = renderToStaticMarkup(
      <LearningCostView settings={DEFAULT_LEARNING_SETTINGS} spend={totals({ requests: 50, unpricedRequests: 50, unreportedRequests: 50 })} />,
    );

    expect(html).toContain('≈$0.00');
    expect(html).toContain('50 without usage reports');
  });
});

describe('paceDays', () => {
  const now = Date.parse('2026-12-04T18:00:00Z');

  it('counts from the first day with learning calls, not the start of the week', () => {
    expect(paceDays([{ date: '2026-12-04' }], '2026-11-28', now)).toBe(1);
    expect(paceDays([{ date: '2026-12-02' }, { date: '2026-12-04' }], '2026-11-28', now)).toBe(2.75);
  });

  it('falls back to the whole window when no day has calls', () => {
    expect(paceDays([], '2026-11-28', now)).toBe(6.75);
  });
});
