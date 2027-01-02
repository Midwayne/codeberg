import { learningFootprint, type FeatureCost } from '@/features/learning/settings/learning-footprint';
import type { LearningSettings } from '@/features/learning/settings/learning-settings-api';
import { spendSummary, useActivitySpend, type ActivitySpend } from './activity-spend';

import './learning-cost.css';

const COST_LABELS: Record<FeatureCost, string> = {
  background: 'Runs on its own',
  'per-use': 'Calls per use',
  context: 'Adds chat context',
  free: 'Free',
};

export function LearningCost({ settings }: { settings: LearningSettings }) {
  return <LearningCostView settings={settings} spend={useActivitySpend('learning')} />;
}

type LearningCostViewProps = { settings: LearningSettings; spend: ActivitySpend | null | undefined };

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
  const { value, detail } = spendSummary(spend, { one: 'call', many: 'calls', none: 'learning calls' });

  return <SpendLines value={value} detail={detail} />;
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
