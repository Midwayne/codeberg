import { useEffect, useState } from 'react';
import type { UsageSummary } from '@agent/core/usage';

import { learningFootprint, type FeatureCost } from '../lib/learning-footprint';
import type { LearningSettings } from '../lib/learning-settings';
import { loadUsage, usageRange } from '../lib/model-usage';
import { DEFAULT_PRICING, estimateSpend, formatSpend, formatUsd } from '../lib/spend-estimate';
import { useProjectApi } from '../lib/project-api';

import './learning-cost.css';

const COST_LABELS: Record<FeatureCost, string> = {
  background: 'Runs on its own',
  'per-use': 'Calls per use',
  context: 'Adds chat context',
  free: 'Free',
};

/** Learning usage across all projects over the last week, and how many days of it have passed. */
type LearningSpend = Pick<UsageSummary, 'totals'> & { days: number };

/**
 * Days the spend covers: from the first day with learning calls (or the window's
 * start) to now, at least one, since today is usually only partly over.
 */
export function paceDays(daily: readonly { date: string }[], start: string, now = Date.now()) {
  const first = daily[0]?.date ?? start;

  return Math.min(7, Math.max(1, (now - Date.parse(first)) / 86_400_000));
}

/** Learning spend over the last week; null when it could not be loaded. */
function useLearningSpend() {
  const { fetch: api } = useProjectApi();
  const [spend, setSpend] = useState<LearningSpend | null>();

  useEffect(() => {
    const controller = new AbortController();

    const range = usageRange('7d');

    loadUsage(range, 1, api, controller.signal, 'learning')
      .then((report) => {
        if (controller.signal.aborted) return;

        setSpend({ totals: report.totals, days: paceDays(report.daily, range.start) });
      })
      .catch(() => !controller.signal.aborted && setSpend(null));

    return () => controller.abort();
  }, [api]);

  return spend;
}

export function LearningCost({ settings }: { settings: LearningSettings }) {
  return <LearningCostView settings={settings} spend={useLearningSpend()} />;
}

type LearningCostViewProps = { settings: LearningSettings; spend: LearningSpend | null | undefined };

export function LearningCostView({ settings, spend }: LearningCostViewProps) {
  const footprint = learningFootprint(settings);
  const percent = Math.round(footprint.score * 100);

  return (
    <section className="learning-cost" aria-label="Learning cost" data-level={footprint.level}>
      <div className="learning-cost-head">
        <Spend spend={spend} />
        <span className="learning-cost-level">{footprint.level}</span>
      </div>

      <div
        role="meter"
        aria-label="How much these settings can spend"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        aria-valuetext={footprint.level}
        className="learning-cost-gauge"
      >
        <span style={{ width: `${percent}%` }} />
      </div>

      <ul className="learning-cost-features" aria-label="Learning features">
        {footprint.features.map((feature) => (
          <li key={feature.id} data-on={feature.on} data-cost={feature.cost} title={COST_LABELS[feature.cost]}>
            <span className="learning-cost-dot" aria-hidden="true" />
            {feature.label}
            <span className="sr-only">{feature.on ? `, on, ${COST_LABELS[feature.cost]}` : ', off'}</span>
          </li>
        ))}
      </ul>

      <CostLegend />
    </section>
  );
}

function Spend({ spend }: { spend: LearningCostViewProps['spend'] }) {
  if (spend === undefined) return <SpendLines value="…" detail="Loading the last 7 days" />;
  if (spend === null) return <SpendLines value="—" detail="Spend is unavailable right now" />;

  const { requests } = spend.totals;

  if (requests === 0) return <SpendLines value={formatUsd(0)} detail="No learning calls in the last 7 days" />;

  const calls = `${requests} ${requests === 1 ? 'call' : 'calls'}`;
  const spent = estimateSpend(spend.totals);
  const month = formatSpend({ ...spent, usd: (spent.usd / spend.days) * 30 });
  const basis = spent.estimated ? ` · estimated at ${DEFAULT_PRICING.model} rates` : '';
  const unreported = spend.totals.unreportedRequests;
  const missing = unreported > 0 ? ` · ${unreported} without usage reports` : '';

  return <SpendLines value={formatSpend(spent)} detail={`${calls} · about ${month} a month at this pace${basis}${missing}`} />;
}

function SpendLines({ value, detail }: { value: string; detail: string }) {
  return (
    <div className="min-w-0">
      <p className="learning-cost-caption">Learning spend · all projects · last 7 days</p>
      <p className="learning-cost-value">{value}</p>
      <p className="learning-cost-detail">{detail}</p>
    </div>
  );
}

function CostLegend() {
  return (
    <p className="learning-cost-legend" aria-hidden="true">
      {(Object.keys(COST_LABELS) as FeatureCost[]).map((cost) => (
        <span key={cost} data-cost={cost}>
          <span className="learning-cost-dot" />
          {COST_LABELS[cost]}
        </span>
      ))}
    </p>
  );
}
