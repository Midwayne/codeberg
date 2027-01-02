import { readJson } from '@/shared/api/http';

/** The fields of an automatic evaluation report that the Training view shows. */
export interface EvaluationReport {
  id: string;
  example_id: string;
  status: 'completed' | 'retrying' | 'failed' | 'superseded' | 'skipped';
  reason?: string;
  updated_at: string;
  self_graded?: true;
  configuration: { candidate: { model: string }; judge?: { model: string } };
  report?: { summary: Record<string, { mean: number | null }> };
  retrieval?: { summary: Record<string, number | null> };
}

/** Reports for the project selected in the header, newest first. */
export async function loadEvaluations(api: typeof fetch): Promise<EvaluationReport[]> {
  const response = await api('/api/learning/evaluations', { cache: 'no-store' });

  return (await readJson<{ reports: EvaluationReport[] }>(response)).reports;
}

/** Scores worth a glance: each judged metric's mean and retrieval recall at 5. */
export function evaluationScores(report: EvaluationReport): string {
  const scores = Object.entries(report.report?.summary ?? {})
    .filter(([, summary]) => summary.mean !== null)
    .map(([name, summary]) => `${name.replaceAll('_', ' ')} ${percent(summary.mean!)}`);

  const recall = report.retrieval?.summary.recall_at_5;
  if (recall !== undefined && recall !== null) scores.push(`recall@5 ${percent(recall)}`);

  return scores.join(' · ') || 'No scores';
}

/** Who graded the answer, so self-graded scores are read with care. */
export function evaluationJudge(report: EvaluationReport): string {
  if (!report.configuration.judge) return 'no judge';

  return report.self_graded ? 'self-graded' : `judged by ${report.configuration.judge.model}`;
}

function percent(value: number): string {
  return `${Math.round(value * 100)}%`;
}
