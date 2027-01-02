import type { DreamingDecision, DreamingReport } from './dreaming-api';

import { actionClass } from '@/shared/ui/button-styles';

type DreamingReportViewProps = {
  report: DreamingReport;
  enabled: boolean;
  busy: boolean;
  onDecision: (action: DreamingDecision) => void;
};

/** An open report: what it would change, then the decision buttons. */
export function DreamingReportView({ report, enabled, busy, onDecision }: DreamingReportViewProps) {
  const count = report.changes.length;

  return (
    <div className="min-w-0 space-y-3 px-2 pb-4">
      <p className="text-sm leading-6 text-muted-foreground">
        {count
          ? `${count} proposed ${count === 1 ? 'change' : 'changes'} from ${report.considered} findings. Open one to compare before and after.`
          : 'No changes proposed. Your findings stay as they are.'}
        {report.omitted > 0 && ` ${report.omitted} more findings were outside this report's size limit.`}
      </p>

      <DreamingChanges report={report} />
      <DreamingOutcome report={report} />
      <DreamingDecisions report={report} busy={busy} enabled={enabled} onDecision={onDecision} />
    </div>
  );
}

function DreamingOutcome({ report }: { report: DreamingReport }) {
  if (report.status !== 'applied') return null;

  if (report.in_effect === false)
    return (
      <p role="status" className="text-sm leading-6 text-destructive">
        No longer in effect: a finding changed after this report was applied, so the original findings are used again.
        Make a new report to tidy them.
      </p>
    );

  return (
    <p className="text-sm leading-6 text-muted-foreground">
      Applied. Chats use these changes while their findings stay the same. Undo keeps any newer findings.
    </p>
  );
}

function DreamingChanges({ report }: { report: DreamingReport }) {
  if (!report.changes.length) return null;

  return (
    <ul className="divide-y divide-border rounded-lg border border-border">
      {report.changes.map((change) => (
        <li key={change.before.id}>
          <details className="group px-3">
            <summary className="flex min-h-11 cursor-pointer items-center justify-between gap-3 py-2 text-sm">
              <span className="min-w-0 break-words">{change.before.title}</span>
              <span className="shrink-0 text-xs text-muted-foreground">
                {change.after.status === 'archived' ? 'Merge duplicate' : 'Update'}
              </span>
            </summary>

            <p className="mb-3 break-words text-sm leading-6 text-muted-foreground">{change.reason}</p>

            <div className="grid min-w-0 gap-4 pb-3 lg:grid-cols-2">
              <ChangeSide label="Before" artifact={change.before} />
              <ChangeSide label="After" artifact={change.after} />
            </div>
          </details>
        </li>
      ))}
    </ul>
  );
}

type Artifact = DreamingReport['changes'][number]['before'];

function ChangeSide({ label, artifact }: { label: string; artifact: Artifact }) {
  return (
    <div className="min-w-0">
      <h5 className="mb-2 text-xs text-muted-foreground">{label}</h5>

      <pre className="max-h-80 overflow-y-auto whitespace-pre-wrap break-words rounded-md bg-muted p-3 text-xs leading-5">
        {artifact.body}
      </pre>

      <p className="mt-2 break-words text-xs leading-5 text-muted-foreground">
        {artifact.source_interactions.length} source investigations · {artifact.claims?.length ?? 0} claims
        {artifact.related_ids?.length ? ` · related: ${artifact.related_ids.join(', ')}` : ''}
        {artifact.merged_into ? ` · merged into ${artifact.merged_into}` : ''}
      </p>
    </div>
  );
}

type DreamingDecisionsProps = Pick<DreamingReportViewProps, 'report' | 'busy' | 'enabled' | 'onDecision'>;

function DreamingDecisions({ report, busy, enabled, onDecision }: DreamingDecisionsProps) {
  const locked = busy || !enabled;
  const count = report.changes.length;

  if (report.status === 'applied')
    return (
      <button type="button" className={actionClass} disabled={locked} onClick={() => onDecision('undo')}>
        Undo report
      </button>
    );

  if (report.status !== 'proposed') return null;

  return (
    <div className="flex flex-wrap gap-2">
      <button
        type="button"
        className={`${actionClass} border-primary bg-primary text-primary-foreground hover:bg-primary/90`}
        disabled={locked || !count}
        onClick={() => onDecision('apply')}
      >
        {count > 1 ? `Apply ${count} changes` : 'Apply report'}
      </button>

      <button type="button" className={actionClass} disabled={locked} onClick={() => onDecision('dismiss')}>
        Dismiss
      </button>
    </div>
  );
}
