import { useEffect, useState } from 'react';
import type { UsageKind, UsageSummary } from './types';

import { loadUsage, usageRange } from './model-usage-api';
import { useProjectApi } from '@/features/projects/project-api';
import { DEFAULT_PRICING, estimateSpend, formatSpend, formatUsd } from './spend-estimate';

/** One activity's usage across all projects over the last week, and how many days of it have passed. */
export type ActivitySpend = Pick<UsageSummary, 'totals'> & { days: number };

/**
 * Days the spend covers: from the first day with calls (or the window's start)
 * to now, at least one, since today is usually only partly over.
 */
export function paceDays(daily: readonly { date: string }[], start: string, now = Date.now()) {
  const first = daily[0]?.date ?? start;

  return Math.min(7, Math.max(1, (now - Date.parse(first)) / 86_400_000));
}

/** Last week's spend on one activity; undefined while loading, null when it could not be loaded. */
export function useActivitySpend(kind: UsageKind, enabled = true) {
  const { fetch: api } = useProjectApi();
  const [spend, setSpend] = useState<ActivitySpend | null>();

  useEffect(() => {
    if (!enabled) return;

    const controller = new AbortController();
    const range = usageRange('7d');

    loadUsage(range, 1, api, controller.signal, kind)
      .then((report) => {
        if (controller.signal.aborted) return;

        setSpend({ totals: report.totals, days: paceDays(report.daily, range.start) });
      })
      .catch(() => !controller.signal.aborted && setSpend(null));

    return () => controller.abort();
  }, [api, kind, enabled]);

  return spend;
}

type Nouns = { one: string; many: string; none: string };

/** The figure and its explanation: count, monthly pace, and how much of it is estimated. */
export function spendSummary(spend: ActivitySpend | null | undefined, nouns: Nouns) {
  if (spend === undefined) return { value: '…', detail: 'Loading the last 7 days' };
  if (spend === null) return { value: '—', detail: 'Spend is unavailable right now' };

  const { requests, unreportedRequests } = spend.totals;

  if (requests === 0) return { value: formatUsd(0), detail: `No ${nouns.none} in the last 7 days` };

  const count = `${requests} ${requests === 1 ? nouns.one : nouns.many}`;
  const spent = estimateSpend(spend.totals);
  const month = formatSpend({ ...spent, usd: (spent.usd / spend.days) * 30 });
  const basis = spent.estimated ? ` · estimated at ${DEFAULT_PRICING.model} rates` : '';
  const missing = unreportedRequests > 0 ? ` · ${unreportedRequests} without usage reports` : '';

  return { value: formatSpend(spent), detail: `${count} · about ${month} a month at this pace${basis}${missing}` };
}
