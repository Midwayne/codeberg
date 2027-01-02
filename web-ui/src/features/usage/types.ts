/** USD rates per million tokens, supplied by the user's provider catalog. */
export interface ModelPricing {
  input: number;
  output: number;
  cacheRead?: number;
  cacheWrite?: number;
}

export interface UsageTokens {
  inputTokens: number | null;
  outputTokens: number | null;
  cacheReadTokens: number | null;
  cacheWriteTokens: number | null;
}

export const USAGE_KINDS = ['chat', 'learning', 'decisions', 'browser'] as const;

export type UsageKind = (typeof USAGE_KINDS)[number];
export type UsageFilter = UsageKind | 'all';

export interface UsageRecord extends UsageTokens {
  id: string;
  timestamp: number;
  model: string;
  key: string;
  kind: UsageKind;
  project?: string;
  projectName?: string;
  costUsd: number | null;
}

export interface UsageTotals {
  requests: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  costUsd: number;
  unpricedRequests: number;
  unreportedRequests: number;
  /** Requests whose provider sent no cache-read count; they add 0 to cached input. */
  unreportedCacheRequests?: number;
  /** Tokens of calls without a price, so spend can be estimated for exactly those calls. */
  unpricedInputTokens?: number;
  unpricedOutputTokens?: number;
  unpricedCacheReadTokens?: number;
}

export interface UsageSummary {
  totals: UsageTotals;
  kinds: Record<UsageKind, UsageTotals>;
  daily: (UsageTotals & { date: string })[];
  models: (UsageTotals & { model: string })[];
}

export interface UsageReport extends UsageSummary {
  failedWrites?: number;
  records: UsageRecord[];
  start: string;
  end: string;
  page: number;
  pageSize: number;
}
