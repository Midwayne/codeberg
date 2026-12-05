import type { UsageFilter, UsageSummary, UsageTotals } from '@agent/core/usage';
import { formatTokens } from '../lib/model-usage';
import { usageActivities } from '../lib/usage-activities';

export function UsageMetrics({ totals, kinds, kind }: Pick<UsageSummary, 'totals' | 'kinds'> & { kind: UsageFilter }) {
  const metrics = [
    { label: 'Input tokens', field: 'inputTokens' },
    { label: 'Cached input', field: 'cacheReadTokens' },
    { label: 'Output tokens', field: 'outputTokens' },
  ] as const;

  return (
    <dl className="grid gap-3 sm:grid-cols-3">
      {metrics.map(({ label, field }) => (
        <div key={label} className="rounded-xl border border-border p-4">
          <dt className="text-sm text-muted-foreground">{label}</dt>
          <dd className="mt-3">
            <span className="text-2xl font-semibold tracking-tight tabular-nums">{formatTokens(totals[field])}</span>
            {field === 'cacheReadTokens' && <CacheWrites tokens={totals.cacheWriteTokens} />}
            {kind === 'all' && <dl aria-label={`${label} by activity`} className="mt-3 space-y-1 border-t border-border pt-3 text-sm tabular-nums">
              {usageActivities.map(([activity, label]) => (
                <div key={activity} className="flex justify-between gap-3">
                  <dt className="text-muted-foreground">{label}</dt><dd>{formatTokens(kinds[activity][field])}</dd>
                </div>
              ))}
            </dl>}
          </dd>
        </div>
      ))}
    </dl>
  );
}

function CacheWrites({ tokens }: { tokens: number }) {
  if (tokens <= 0) return null;

  return (
    <p className="mt-1 text-xs text-muted-foreground tabular-nums">
      {formatTokens(tokens)} written to cache
    </p>
  );
}

export function UsageCoverage({ totals }: { totals: UsageTotals }) {
  const uncached = totals.unreportedCacheRequests ?? 0;

  return (
    <div className="max-w-prose space-y-1 text-xs leading-5 text-muted-foreground">
      <p>Provider-reported tokens. Input includes cached input and cache writes. Chat includes conversation summarization; Learning includes background learning model calls; Decisions includes decisions API calls; Browser Use includes the browser agent’s model calls.</p>
      {totals.unreportedRequests > 0 && <p>{totals.unreportedRequests.toLocaleString()} requests have incomplete token reporting. Token totals include only reported counts.</p>}
      {uncached > 0 && <p>{uncached.toLocaleString()} requests did not report cached input. Cached input includes only reported counts.</p>}
    </div>
  );
}
