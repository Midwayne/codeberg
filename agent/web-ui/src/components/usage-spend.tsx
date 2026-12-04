import type { UsageFilter, UsageSummary } from '@agent/core/usage';
import { DEFAULT_PRICING, estimateSpend, formatSpend } from '../lib/spend-estimate';
import { usageActivities } from '../lib/usage-activities';
import './usage-spend.css';

type UsageSpendProps = Pick<UsageSummary, 'totals' | 'kinds'> & { kind: UsageFilter };

/** Spend for the selected range: real prices where the catalog has them, default rates elsewhere. */
export function UsageSpend({ totals, kinds, kind }: UsageSpendProps) {
  const total = estimateSpend(totals);
  const parts = kind === 'all' ? usageActivities.map(([activity, label]) => ({
    activity, label, spend: estimateSpend(kinds[activity]),
  })) : [];

  return (
    <section className="usage-spend" aria-label="Spend">
      <div>
        <p className="usage-spend-caption">Spend</p>
        <p className="usage-spend-value">{formatSpend(total)}</p>
      </div>

      {total.usd > 0 && parts.length > 0 && <SpendBar parts={parts} total={total.usd} />}

      {parts.length > 0 && (
        <dl className="usage-spend-rows">
          {parts.map(({ activity, label, spend }) => (
            <div key={activity} data-kind={activity}>
              <dt><span className="usage-spend-dot" aria-hidden="true" />{label}</dt>
              <dd>{formatSpend(spend)}</dd>
            </div>
          ))}
        </dl>
      )}

      {total.estimated && (
        <p className="usage-spend-note">≈ includes calls without catalog prices, estimated at {DEFAULT_PRICING.model} rates.</p>
      )}
    </section>
  );
}

type Part = { activity: string; label: string; spend: ReturnType<typeof estimateSpend> };

/** Each activity's share of spend; segments grow in from the left. */
function SpendBar({ parts, total }: { parts: Part[]; total: number }) {
  const shown = parts.filter(({ spend }) => spend.usd > 0);
  const label = shown.map(({ label, spend }) => `${label} ${formatSpend(spend)}`).join(', ');

  return (
    <div className="usage-spend-bar" role="img" aria-label={`Spend by activity: ${label}`}>
      {shown.map(({ activity, spend }) => (
        <span key={activity} data-kind={activity} style={{ width: `${(spend.usd / total) * 100}%` }} />
      ))}
    </div>
  );
}
