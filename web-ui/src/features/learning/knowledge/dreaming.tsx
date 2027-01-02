import { LoadingBoundary } from '@/shared/ui/loading';
import { actionClass } from '@/shared/ui/button-styles';
import { DreamingReportList } from './dreaming-list';
import { Toggle } from '@/features/learning/settings/learning-controls';
import { useDreamingPanel } from './use-dreaming-panel';
import { useProjectApi } from '@/features/projects/project-api';

import { ErrorNotice } from '@/shared/ui/ui';

type DreamingPanelProps = {
  /** Learning and codebase knowledge are both on, so reports can be made and decided. */
  enabled: boolean;
  checked: boolean;
  locked: boolean;
  onToggle: (value: boolean) => void;
};

/** Daily reports in one card: the switch, the reports, and each report's review. */
export function DreamingPanel(props: DreamingPanelProps) {
  const { project } = useProjectApi();

  return <DreamingPanelBody key={project?.id ?? 'default'} {...props} />;
}

function DreamingPanelBody(props: DreamingPanelProps) {
  const state = useDreamingPanel({ enabled: props.enabled });

  return <DreamingPanelView {...props} state={state} />;
}

type DreamingState = ReturnType<typeof useDreamingPanel>;
type DreamingPanelViewProps = DreamingPanelProps & { state: DreamingState };

function DreamingPanelView({ enabled, checked, locked, onToggle, state }: DreamingPanelViewProps) {
  return (
    <section aria-label="Daily reports" className="py-5">
      <div className="rounded-xl border border-border px-4">
        <Toggle
          label="Daily reports"
          description="Once a day, Codeberg proposes merging duplicate findings and linking related ones. Nothing changes until you apply a report."
          impact="One model call per report"
          checked={checked}
          disabled={locked}
          onChange={onToggle}
        />

        <div className="space-y-3 border-t border-border py-4">
          <DreamingNotices enabled={enabled} state={state} />

          <LoadingBoundary loading={!state.dashboard && !state.error} label="Loading reports…" kind="list">
            {state.dashboard && (
              <DreamingReportList
                dashboard={state.dashboard}
                report={state.report}
                enabled={enabled}
                busy={state.busy}
                onOpen={(id) => void state.select(id)}
                onClose={state.close}
                onDecision={(action) => void state.act(action)}
              />
            )}
          </LoadingBoundary>

          <MakeReportButton state={state} enabled={enabled} />
        </div>
      </div>
    </section>
  );
}

type DreamingNoticesProps = { enabled: boolean; state: DreamingState };

function DreamingNotices({ enabled, state }: DreamingNoticesProps) {
  const status = state.notice || (state.pending ? 'Making a report… You can keep chatting while it runs.' : '');

  return (
    <>
      {!enabled && (
        <p className="text-sm leading-6 text-muted-foreground">
          Turn on Codebase knowledge to make and apply reports. Earlier reports stay readable.
        </p>
      )}

      {enabled && state.dashboard && !state.dashboard.canGenerate && (
        <p className="text-sm leading-6 text-muted-foreground">
          Reports need a learning model in Models and at least one knowledge category.
        </p>
      )}

      {state.error && (
        <ErrorNotice
          title="Could not update daily reports"
          detail={state.error}
          onRetry={() => state.setRetry((value) => value + 1)}
        />
      )}

      {status && (
        <p role="status" className="text-sm leading-6 text-muted-foreground">
          {status}
        </p>
      )}

      <DreamingJobErrors state={state} />
    </>
  );
}

function DreamingJobErrors({ state }: { state: DreamingState }) {
  return state.dashboard?.jobs
    .filter((job) => job.last_error)
    .map((job) => (
      <p key={job.job_id} role="alert" className="break-words text-sm leading-6 text-destructive">
        {job.status === 'failed' ? 'The report could not be made.' : 'The report will be retried.'} {job.last_error}{' '}
        Check the learning model in Models, then make a new report.
      </p>
    ));
}

type MakeReportButtonProps = { state: DreamingState; enabled: boolean };

function MakeReportButton({ state, enabled }: MakeReportButtonProps) {
  const unavailable = !enabled || !state.dashboard?.canGenerate || Boolean(state.pending);

  return (
    <button
      type="button"
      className={actionClass}
      disabled={state.busy || unavailable}
      onClick={() => void state.act()}
    >
      {state.busy && !state.report ? 'Starting…' : 'Make a report now'}
    </button>
  );
}

export { DreamingReportList } from './dreaming-list';
export { DreamingReportView } from './dreaming-report';
