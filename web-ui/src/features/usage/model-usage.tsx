import { LoadingBoundary, LoadingStatus } from '@/shared/ui/loading';
import type { UsageFilter, UsageReport } from './types';
import { useModelUsage } from './use-model-usage';
import { UsageControls, type UsageControlsProps } from './usage-controls';
import { UsageCoverage, UsageMetrics } from './usage-summary';
import { UsageSpend } from './usage-spend';
import { UsageChart } from './usage-chart';
import { UsageHistory, UsageModels } from './usage-history';
import { ErrorNotice } from '@/shared/ui/ui';
import { buttonClass } from '@/shared/ui/button-styles';

export function ModelUsagePanel() {
  const state = useModelUsage();

  return <UsageView {...state} />;
}

type UsageViewProps = UsageControlsProps & {
  report?: UsageReport;
  loading?: boolean;
  error?: string;
  onPage: (page: number) => void;
  onRetry?: () => void;
};

export function UsageView({ report, error, loading = !report, onPage, onRetry, ...controls }: UsageViewProps) {
  return (
    <section className="space-y-5" aria-label="Model usage" aria-busy={loading}>
      <div className="flex items-start justify-between gap-3">
        <div><h2 className="settings-panel-heading text-lg font-semibold">Usage</h2><p className="mt-1 text-sm text-muted-foreground">All projects · tokens and spend</p></div>
        {onRetry && <button type="button" className={buttonClass} onClick={onRetry}>Refresh</button>}
      </div>
      <UsageControls {...controls} />
      {error && <ErrorNotice title="Could not load or export usage" detail={error} onRetry={onRetry ?? (() => undefined)} />}
      <LoadingStatus active={loading && Boolean(report)} label="Updating usage…" />
      <LoadingBoundary loading={!report && !error} label="Loading usage…" kind="chart">
        {report && <UsageContent report={report} onPage={onPage} kind={controls.kind} />}
      </LoadingBoundary>
    </section>
  );
}

function UsageContent({ report, onPage, kind }: { report: UsageReport; onPage: (page: number) => void; kind: UsageFilter }) {
  return (
    <div className="space-y-5">
      <UsageMetrics totals={report.totals} kinds={report.kinds} kind={kind} />
      <UsageSpend totals={report.totals} kinds={report.kinds} kind={kind} />
      {Boolean(report.failedWrites) && <p role="alert" className="text-sm text-destructive">{report.failedWrites} requests could not be saved since the server started. Usage totals are incomplete. Check the server’s storage and logs.</p>}
      <UsageCoverage totals={report.totals} />
      {report.totals.requests > 0 ? <>
        <UsageChart report={report} />
        {report.models.length > 0 && <UsageModels models={report.models} />}
        <UsageHistory report={report} onPage={onPage} />
      </> : <div className="rounded-xl border border-dashed border-border px-5 py-10 text-center">
        <h3 className="font-medium">No {kind === 'all' ? '' : `${kind} `}usage recorded for this period</h3>
        <p className="mx-auto mt-2 max-w-md text-sm leading-6 text-muted-foreground">Tracking starts with new model calls after this update. Choose another activity or date range, or refresh after a matching call completes. Earlier usage is unavailable.</p>
      </div>}
    </div>
  );
}
