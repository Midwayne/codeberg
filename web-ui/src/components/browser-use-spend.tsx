import { spendSummary, useActivitySpend, type ActivitySpend } from '../lib/activity-spend';

const NOUNS = { one: 'task', many: 'tasks', none: 'browser tasks' };

/** Last week's Browser Use spend, loaded only while Browser Use is on. */
export function BrowserUseSpend({ enabled }: { enabled: boolean }) {
  const spend = useActivitySpend('browser', enabled);

  return enabled ? <BrowserUseSpendView spend={spend} /> : null;
}

export function BrowserUseSpendView({ spend }: { spend: ActivitySpend | null | undefined }) {
  const { value, detail } = spendSummary(spend, NOUNS);

  return (
    <section aria-label="Browser Use spend" className="flex items-baseline gap-3 rounded-lg border border-border px-4 py-3">
      <p className="text-lg font-semibold tabular-nums">{value}</p>

      <div className="min-w-0 text-xs leading-5 text-muted-foreground">
        <p>Browser Use spend · all projects · last 7 days</p>
        <p>{detail}</p>
      </div>
    </section>
  );
}
