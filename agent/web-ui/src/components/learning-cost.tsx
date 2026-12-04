import { useEffect, useState } from 'react';
import type { UsageTotals } from '@agent/core/usage';

import { learningFootprint, type FeatureCost } from '../lib/learning-footprint';
import type { LearningSettings } from '../lib/learning-settings';
import { formatTokens, loadUsage, usageRange } from '../lib/model-usage';
import { useProjectApi } from '../lib/project-api';

import './learning-cost.css';

const COST_LABELS: Record<FeatureCost, string> = {
  background: 'Runs on its own',
  'per-use': 'Calls per use',
  context: 'Adds chat context',
  free: 'Free',
};

const usd = new Intl.NumberFormat(undefined, { style: 'currency', currency: 'USD' });

/** Learning spend over the last week; null when it could not be loaded. */
function useLearningSpend() {
  const { fetch: api } = useProjectApi();
  const [spend, setSpend] = useState<UsageTotals | null>();

  useEffect(() => {
    const controller = new AbortController();

    loadUsage(usageRange('7d'), 1, api, controller.signal, 'learning')
      .then((report) => !controller.signal.aborted && setSpend(report.totals))
      .catch(() => !controller.signal.aborted && setSpend(null));

    return () => controller.abort();
  }, [api]);

  return spend;
}

export function LearningCost({ settings }: { settings: LearningSettings }) {
  return <LearningCostView settings={settings} spend={useLearningSpend()} />;
}

type LearningCostViewProps = { settings: LearningSettings; spend: UsageTotals | null | undefined };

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
  if (spend.requests === 0) return <SpendLines value={usd.format(0)} detail="No learning calls in the last 7 days" />;

  const calls = `${spend.requests} ${spend.requests === 1 ? 'call' : 'calls'}`;

  if (spend.costUsd === 0 && spend.unpricedRequests > 0) {
    const tokens = formatTokens(spend.inputTokens + spend.outputTokens);

    return <SpendLines value={`${tokens} tokens`} detail={`${calls} · no prices set for the learning model`} />;
  }

  const month = usd.format((spend.costUsd / 7) * 30);

  return <SpendLines value={usd.format(spend.costUsd)} detail={`${calls} · about ${month} a month at this pace`} />;
}

function SpendLines({ value, detail }: { value: string; detail: string }) {
  return (
    <div className="min-w-0">
      <p className="learning-cost-caption">Learning spend · last 7 days</p>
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
