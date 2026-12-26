import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { UsageChart } from './usage-chart';
import { UsageView } from './model-usage';
import type { UsageReport } from '@agent/core/usage';

const totals = { requests: 0, inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0,
  costUsd: 0, unpricedRequests: 0, unreportedRequests: 0 };
const report: UsageReport = { totals, kinds: { chat: totals, learning: totals, decisions: totals, browser: totals }, records: [], daily: [], models: [], start: '2026-10-01',
  end: '2026-10-08', page: 1, pageSize: 25 };
const props = { range: { start: report.start, end: report.end }, preset: 'mtd', onRange: () => undefined,
  onPreset: () => undefined, onPage: () => undefined, onExport: () => undefined, exporting: false,
  kind: 'all' as const, onKind: () => undefined };

describe('Usage view', () => {
  it('shows input and output metrics with the date and export controls', () => {
    const html = renderToStaticMarkup(<UsageView {...props} report={report} />);

    expect(html).toContain('All projects');
    expect(html).toContain('Input tokens');
    expect(html).toContain('Output tokens');
    expect(html).not.toContain('Total tokens');
    expect(html).toMatch(/Spend<\/p><p[^>]*>\$0\.00</);
    expect(html).toContain('Export CSV');
    expect(html).toContain('Last month');
    expect(html).toContain('No usage recorded');
    expect(html).toContain('Tracking starts');
    expect(html).not.toContain('Included');
  });

  it('keeps existing metrics visible and announces a pending refresh', () => {
    const html = renderToStaticMarkup(<UsageView {...props} report={report} loading />);

    expect(html).toContain('Updating usage…');
    expect(html).toContain('Input tokens');
    expect(html).toContain('Output tokens');
    expect(html).toContain('aria-busy="true"');
    expect(html).not.toContain('inert=""');
  });

  it('separates chat, learning and decisions input/output contributions in the combined view', () => {
    const html = renderToStaticMarkup(<UsageView {...props} report={{ ...report,
      totals: { ...totals, requests: 3, inputTokens: 350, outputTokens: 50 },
      kinds: {
        chat: { ...totals, requests: 1, inputTokens: 100, outputTokens: 20 },
        learning: { ...totals, requests: 1, inputTokens: 200, outputTokens: 30 },
        decisions: { ...totals, requests: 1, inputTokens: 50, outputTokens: 0 },
        browser: totals,
      },
    }} />);

    expect(html).toContain('aria-label="Usage activity"');
    expect(html).toContain('aria-label="Input tokens by activity"');
    expect(html).toContain('aria-label="Output tokens by activity"');
    expect(html).toMatch(/Chat<\/dt><dd[^>]*>100<\/dd>/);
    expect(html).toMatch(/Learning<\/dt><dd[^>]*>200<\/dd>/);
    expect(html).toMatch(/Chat<\/dt><dd[^>]*>20<\/dd>/);
    expect(html).toMatch(/Learning<\/dt><dd[^>]*>30<\/dd>/);
    expect(html).toMatch(/Decisions<\/dt><dd[^>]*>50<\/dd>/);
    expect(html).toMatch(/Decisions<\/dt><dd[^>]*>0<\/dd>/);
  });

  it('names the selected activity and its empty state', () => {
    const html = renderToStaticMarkup(<UsageView {...props} kind="learning" report={report} />);

    expect(html).toContain('aria-pressed="true"');
    expect(html).toMatch(/aria-pressed="true"[^>]*>Learning<\/button>/);
    expect(html).toContain('No learning usage recorded for this period');
    expect(html).not.toContain('tokens by activity');
  });

  it('marks missing token reporting without requiring model prices', () => {
    const html = renderToStaticMarkup(<UsageView {...props} report={{ ...report,
      totals: { ...totals, requests: 1, unpricedRequests: 1, unreportedRequests: 1 },
      records: [{ id: '1', timestamp: Date.UTC(2026, 9, 1), model: 'custom:model', key: 'custom:variant',
        projectName: 'Alpha', kind: 'learning', inputTokens: null, outputTokens: null,
        cacheReadTokens: null, cacheWriteTokens: null, costUsd: null }],
    }} />);

    expect(html).not.toContain('Unpriced');
    expect(html).not.toContain('models.yml');
    expect(html).toContain('incomplete token reporting');
    expect(html).toContain('Not reported');
    expect(html).toContain('Alpha');
    expect(html).toContain('Learning');
  });

  it('shows cached input beside input and output across metrics and desktop/mobile history', () => {
    const activity = { ...totals, requests: 1, inputTokens: 1234, outputTokens: 567,
      cacheReadTokens: 900, cacheWriteTokens: 100, costUsd: 0.5 };
    const html = renderToStaticMarkup(<UsageView {...props} report={{ ...report,
      totals: activity,
      daily: [{ ...activity, date: report.start }],
      models: [{ ...activity, model: 'custom:model' }],
      records: [{ id: '1', timestamp: Date.UTC(2026, 9, 1), model: 'custom:model', key: 'custom:variant',
        projectName: 'Alpha', kind: 'chat', inputTokens: 1234, outputTokens: 567,
        cacheReadTokens: 900, cacheWriteTokens: 100, costUsd: 0.5 }],
    }} />);

    expect(html).toContain('1.2K input');
    expect(html).toContain('567 output');
    expect(html).toContain('Daily input tokens chart');
    expect(html).toContain('>Input tokens</th>');
    expect(html).toContain('>Output tokens</th>');

    expect(html).toMatch(/Cached input<\/dt><dd[^>]*><span[^>]*>900</);
    expect(html).toContain('100 written to cache');
    expect(html).toContain('>Cached input</th>');
    expect(html).toContain('900 cached');
    expect(html).toMatch(/<td[^>]*>1\.2K<\/td><td[^>]*>900<\/td><td[^>]*>567<\/td>/);
  });

  it('marks a request without cache reporting instead of showing no cache use', () => {
    const html = renderToStaticMarkup(<UsageView {...props} report={{ ...report,
      totals: { ...totals, requests: 1, inputTokens: 40, outputTokens: 5, unreportedCacheRequests: 1 },
      records: [{ id: '1', timestamp: Date.UTC(2026, 9, 1), model: 'custom:model', key: 'custom:model',
        kind: 'chat', inputTokens: 40, outputTokens: 5, cacheReadTokens: null, cacheWriteTokens: null, costUsd: null }],
    }} />);

    expect(html).toMatch(/<td[^>]*>40<\/td><td[^>]*>Not reported<\/td><td[^>]*>5<\/td>/);
    expect(html).toContain('cache not reported');
    expect(html).toContain('1 requests did not report cached input');
    expect(html).not.toContain('written to cache');
  });

  it('labels decisions in activity controls and both desktop and mobile request history', () => {
    const html = renderToStaticMarkup(<UsageView {...props} kind="decisions" report={{ ...report,
      totals: { ...totals, requests: 1, inputTokens: 50, outputTokens: 0 },
      records: [{ id: 'decision', timestamp: Date.UTC(2026, 9, 1), model: 'openai:gpt-6-luna', key: 'openai:decisions',
        kind: 'decisions', inputTokens: 50, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0, costUsd: null }],
    }} />);

    expect(html).toMatch(/aria-pressed="true"[^>]*>Decisions<\/button>/);
    expect(html).toMatch(/>Decisions<\/span><div/);
    expect(html).toContain('Unassigned · Decisions');
    expect(html).not.toContain('tokens by activity');
  });

  it('adds real spend to unpriced calls estimated at default rates, split by activity', () => {
    const chat = { ...totals, requests: 1, inputTokens: 1000, costUsd: 1 };
    const browser = { ...totals, requests: 2, inputTokens: 1_000_000, unpricedRequests: 2,
      unpricedInputTokens: 1_000_000, unpricedOutputTokens: 0, unpricedCacheReadTokens: 0 };
    const all = { ...totals, requests: 3, inputTokens: 1_001_000, costUsd: 1, unpricedRequests: 2,
      unpricedInputTokens: 1_000_000, unpricedOutputTokens: 0, unpricedCacheReadTokens: 0 };
    const html = renderToStaticMarkup(<UsageView {...props} report={{ ...report, totals: all,
      kinds: { chat, learning: totals, decisions: totals, browser } }} />);

    expect(html).toMatch(/Spend<\/p><p[^>]*>≈\$1\.10</);
    expect(html).toMatch(/Browser Use<\/dt><dd[^>]*>≈\$0\.10<\/dd>/);
    expect(html).toMatch(/Chat<\/dt><dd[^>]*>\$1\.00<\/dd>/);
    expect(html).toContain('aria-label="Spend by activity: Chat $1.00, Browser Use ≈$0.10"');
  });

  it('shows exact spend for one activity without the split or the estimate note', () => {
    const chat = { ...totals, requests: 1, inputTokens: 1000, costUsd: 2 };
    const html = renderToStaticMarkup(<UsageView {...props} kind="chat" report={{ ...report, totals: chat }} />);

    expect(html).toMatch(/Spend<\/p><p[^>]*>\$2\.00</);
    expect(html).not.toContain('Spend by activity');
    expect(html).not.toContain('≈');
  });
});

it('formats sparse daily bars in the browser locale without constructing a formatter per label', () => {
  const values = { ...totals, date: report.start, inputTokens: 1234, outputTokens: 9876543 };
  const compact = new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 1 });
  const constructors = vi.spyOn(Intl, 'NumberFormat');

  try {
    const html = renderToStaticMarkup(<UsageChart report={{ ...report, daily: [values] }} />);

    expect(html.match(/role="img"/g)).toHaveLength(7);
    expect(html).toContain(compact.format(values.inputTokens));
    expect(html).toContain(compact.format(values.outputTokens));
    expect(constructors.mock.calls.length).toBeLessThanOrEqual(1);
  } finally {
    constructors.mockRestore();
  }
});
