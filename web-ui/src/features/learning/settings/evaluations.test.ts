import { expect, it } from 'vitest';

import { evaluationJudge, evaluationScores, type EvaluationReport } from './evaluations';

const report: EvaluationReport = {
  id: 'evaluation-1',
  example_id: 'example-1',
  status: 'completed',
  updated_at: '2026-12-02T00:00:00.000Z',
  configuration: { candidate: { model: 'openai:gpt-4o' }, judge: { model: 'anthropic:claude' } },
  report: { summary: { exact_match: { mean: 1 }, factuality: { mean: 0.5 }, valid_json: { mean: null } } },
  retrieval: { summary: { recall_at_5: 0.8 } },
};

it('summarizes scored metrics and skips those without a score', () => {
  expect(evaluationScores(report)).toBe('exact match 100% · factuality 50% · recall@5 80%');
  expect(evaluationScores({ ...report, report: undefined, retrieval: undefined })).toBe('No scores');
});

it('says who graded the answer', () => {
  expect(evaluationJudge(report)).toBe('judged by anthropic:claude');
  expect(evaluationJudge({ ...report, self_graded: true })).toBe('self-graded');
  expect(evaluationJudge({ ...report, configuration: { candidate: report.configuration.candidate } })).toBe('no judge');
});
