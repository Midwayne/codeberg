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
            {field === 'cacheReadTokens' && totals.cacheWriteTokens > 0 && <p className="mt-1 text-xs text-muted-foreground tabular-nums">{formatTokens(totals.cacheWriteTokens)} written to cache</p>}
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

export function UsageCoverage({ totals }: { totals: UsageTotals }) {
  return (
    <div className="space-y-1 text-xs leading-5 text-muted-foreground">
      <p>Provider-reported tokens. Input includes cached input and cache writes. Chat includes conversation summarization; Learning includes background learning model calls; Decisions includes decisions API calls; Browser Use includes the browser agent’s model calls.</p>
      {totals.unreportedRequests > 0 && <p>{totals.unreportedRequests.toLocaleString()} requests have incomplete token reporting. Token totals include only reported counts.</p>}
    </div>
  );
}
