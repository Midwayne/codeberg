import { ChevronDown } from 'lucide-react';

import { DreamingReportView } from './dreaming-report';

import type { DreamingDashboard, DreamingDecision, DreamingReport } from '../lib/dreaming';

type DreamingSummary = DreamingDashboard['reports'][number];

type DreamingReportListProps = {
  dashboard: DreamingDashboard;
  /** The open report, loaded in full. */
  report?: DreamingReport;
  enabled: boolean;
  busy: boolean;
  onOpen: (id: string) => void;
  onClose: () => void;
  onDecision: (action: DreamingDecision) => void;
};

/** Reports newest first; a report opens in place, under its own row. */
export function DreamingReportList({ dashboard, report, enabled, busy, onOpen, onClose, onDecision }: DreamingReportListProps) {
  if (!dashboard.reports.length)
    return (
      <p className="text-sm leading-6 text-muted-foreground">
        No reports yet. With daily reports on, one arrives after a day with new findings. You can also make one now.
      </p>
    );

  return (
    <ul aria-label="Daily reports" className="-mx-2 divide-y divide-border">
      {dashboard.reports.map((summary) => {
        const open = report?.id === summary.id;

        return (
          <li key={summary.id} className="py-1">
            <ReportRow summary={summary} open={open} onToggle={() => (open ? onClose() : onOpen(summary.id))} />

            {open && (
              <DreamingReportView report={report} enabled={enabled} busy={busy} onDecision={onDecision} />
            )}
          </li>
        );
      })}
    </ul>
  );
}

type ReportRowProps = { summary: DreamingSummary; open: boolean; onToggle: () => void };

function ReportRow({ summary, open, onToggle }: ReportRowProps) {
  const changes = summary.changes.length;

  return (
    <button
      type="button"
      aria-expanded={open}
      onClick={onToggle}
      className="flex min-h-11 w-full items-center gap-3 rounded-lg px-2 py-2 text-start text-sm hover:bg-accent"
    >
      <span className="min-w-0 flex-1">
        <span className="block break-words">{summary.summary || 'Knowledge report'}</span>
        <span className="mt-1 block text-xs text-muted-foreground">
          {reportDate(summary.created_at)} · {changes ? `${changes} ${changes === 1 ? 'change' : 'changes'}` : 'No changes'}
        </span>
      </span>

      <ReportStatus summary={summary} />

      <ChevronDown
        aria-hidden="true"
        className={`size-4 shrink-0 text-muted-foreground transition-transform ${open ? 'rotate-180' : ''}`}
      />
    </button>
  );
}

/** What the reader should do with each report, in their words rather than the stored status. */
export function reportStatus(summary: Pick<DreamingSummary, 'status' | 'in_effect'>): string {
  switch (summary.status) {
    case 'proposed':
      return 'Needs review';
    case 'applied':
      return summary.in_effect === false ? 'No longer in effect' : 'Applied';
    case 'undone':
      return 'Undone';
    case 'dismissed':
      return 'Dismissed';
    default: {
      const never: never = summary.status;

      return never;
    }
  }
}

function ReportStatus({ summary }: { summary: DreamingSummary }) {
  const review = summary.status === 'proposed';

  return (
    <span
      className={`inline-flex shrink-0 items-center gap-1.5 rounded-full border border-border px-2 py-0.5 text-xs ${review ? 'text-foreground' : 'text-muted-foreground'}`}
    >
      {review && <span aria-hidden="true" className="size-1.5 rounded-full bg-primary" />}
      {reportStatus(summary)}
    </span>
  );
}

function reportDate(iso: string): string {
  return new Date(iso).toLocaleString(undefined, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
}
