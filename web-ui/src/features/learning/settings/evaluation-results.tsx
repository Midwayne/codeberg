import { useCallback, useEffect, useState } from 'react';

import { actionClass } from '@/shared/ui/button-styles';

import { evaluationJudge, evaluationScores, loadEvaluations, type EvaluationReport } from './evaluations';
import { useProjectApi } from '@/features/projects/project-api';

function useEvaluations() {
  const { fetch: api } = useProjectApi();
  const [reports, setReports] = useState<EvaluationReport[]>();
  const [error, setError] = useState('');

  const refresh = useCallback(() => {
    setError('');

    loadEvaluations(api)
      .then(setReports)
      .catch((cause: unknown) => setError(cause instanceof Error ? cause.message : String(cause)));
  }, [api]);

  useEffect(refresh, [refresh]);

  return { reports, error, refresh };
}

/** Results of automatic evaluations for held-out examples in this project. */
export function EvaluationResults() {
  const { reports, error, refresh } = useEvaluations();

  return (
    <section className="space-y-3 border-b border-border pb-6" aria-labelledby="evaluation-results-heading">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <h3 id="evaluation-results-heading" className="text-sm font-semibold">
          Evaluation results
        </h3>
        <button type="button" className={actionClass} onClick={refresh}>
          Refresh
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm leading-6 text-destructive">
          Could not load evaluation results. {error}
        </p>
      )}
      {reports && <EvaluationList reports={reports} />}
    </section>
  );
}

export function EvaluationList({ reports }: { reports: EvaluationReport[] }) {
  if (!reports.length)
    return (
      <p className="text-xs leading-5 text-muted-foreground">
        None yet. Approve an example with <strong>Test the agent</strong> while Evaluations are on in Settings → Learning.
      </p>
    );

  return (
    <ul className="divide-y divide-border text-sm" aria-label="Evaluation results">
      {reports.map((report) => (
        <li key={report.id} className="py-2">
          <span className="block break-words">
            {report.configuration.candidate.model} · <span className="capitalize">{report.status}</span>
            {report.reason ? ` — ${report.reason}` : ''}
          </span>
          <span className="block text-xs text-muted-foreground">
            {evaluationScores(report)} · {evaluationJudge(report)} · {new Date(report.updated_at).toLocaleString()}
          </span>
        </li>
      ))}
    </ul>
  );
}
