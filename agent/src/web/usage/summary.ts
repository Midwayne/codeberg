import type { UsageRecord, UsageSummary, UsageTotals } from '../../core/usage.js';

function empty(): UsageTotals {
  return { requests: 0, inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0,
    costUsd: 0, unpricedRequests: 0, unreportedRequests: 0, unreportedCacheRequests: 0,
    unpricedInputTokens: 0, unpricedOutputTokens: 0, unpricedCacheReadTokens: 0 };
}

function add(total: UsageTotals, row: UsageRecord) {
  total.requests++;
  total.inputTokens += row.inputTokens ?? 0;
  total.outputTokens += row.outputTokens ?? 0;
  total.cacheReadTokens += row.cacheReadTokens ?? 0;
  total.cacheWriteTokens += row.cacheWriteTokens ?? 0;
  total.costUsd += row.costUsd ?? 0;
  total.unpricedRequests += Number(row.costUsd === null);
  total.unreportedRequests += Number(row.inputTokens === null || row.outputTokens === null);
  total.unreportedCacheRequests = (total.unreportedCacheRequests ?? 0) + Number(row.cacheReadTokens === null);

  if (row.costUsd === null) addUnpriced(total, row);
}

function addUnpriced(total: UsageTotals, row: UsageRecord) {
  total.unpricedInputTokens = (total.unpricedInputTokens ?? 0) + (row.inputTokens ?? 0);
  total.unpricedOutputTokens = (total.unpricedOutputTokens ?? 0) + (row.outputTokens ?? 0);
  total.unpricedCacheReadTokens = (total.unpricedCacheReadTokens ?? 0) + (row.cacheReadTokens ?? 0);
}

export function summarizeUsage(rows: UsageRecord[]): UsageSummary {
  const totals = empty();
  const kinds = { chat: empty(), learning: empty(), decisions: empty(), browser: empty() };
  const daily = new Map<string, UsageTotals>();
  const models = new Map<string, UsageTotals>();

  for (const row of rows) {
    const date = new Date(row.timestamp).toISOString().slice(0, 10);
    const day = daily.get(date) ?? empty();
    const model = models.get(row.model) ?? empty();
    add(totals, row);
    add(kinds[row.kind], row);
    add(day, row);
    add(model, row);
    daily.set(date, day);
    models.set(row.model, model);
  }

  return { totals, kinds,
    daily: [...daily].sort(([a], [b]) => a.localeCompare(b)).map(([date, total]) => ({ date, ...total })),
    models: [...models].sort(([a], [b]) => a.localeCompare(b)).map(([model, total]) => ({ model, ...total })),
  };
}
