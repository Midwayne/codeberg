import type { DatasetExample } from './datasets.js';
import { average, complexityBucket, strings } from './metrics/summary.js';
import type { RetrievalReport, RetrievalRun, RetrievalScore } from './metrics/types.js';

/** Accept runs from any retriever or retrieval agent against the same held-out IDs. */
export function scoreRetrievalRuns(evals: DatasetExample[], runs: RetrievalRun[]): RetrievalReport {
  const byId = new Map(runs.map((run) => [run.eval_id, run]));
  const results: RetrievalScore[] = evals
    .filter((example) => example.kind === 'retrieval')
    .flatMap((example) => {
      const run = byId.get(example.id);
      if (!run || !Array.isArray(run.hits)) return [];

      return [scoreRun(example, run)];
    });

  const groups = new Map<string, RetrievalScore[]>();
  for (const row of results) {
    const key = complexityBucket(row);
    const group = groups.get(key) ?? [];
    group.push(row);
    groups.set(key, group);
  }

  const retrievalCount = evals.filter((example) => example.kind === 'retrieval').length;

  return {
    evaluated: results.length,
    missing: retrievalCount - results.length,
    results,
    summary: {
      recall_at_1: average(results, 'recall_at_1'),
      recall_at_5: average(results, 'recall_at_5'),
      recall_at_10: average(results, 'recall_at_10'),
      task_success: average(results, 'task_success'),
      tool_calls: average(results, 'tool_calls'),
      retrieved_tokens: average(results, 'retrieved_tokens'),
      latency_ms: average(results, 'latency_ms'),
    },
    by_complexity: Object.fromEntries(
      [...groups].map(([key, rows]) => [
        key,
        {
          count: rows.length,
          recall_at_5: average(rows, 'recall_at_5'),
          task_success: average(rows, 'task_success'),
          tool_calls: average(rows, 'tool_calls'),
        },
      ]),
    ),
  };
}

export type { RetrievalRun } from './metrics/types.js';

function scoreRun(example: DatasetExample, run: RetrievalRun): RetrievalScore {
  const oracle = example.review?.oracle ?? {};
  const files = strings(oracle.files);
  const repos = strings(oracle.repositories);
  const symbols = strings(oracle.symbols);
  const recall = (k: number) =>
    files.length
      ? files.filter((file) => run.hits.slice(0, k).some((hit) => hit.path === file)).length /
        files.length
      : null;

  return {
    eval_id: example.id,
    source_interaction_id: example.source_interaction_id,
    repository_commits: example.repositories.map((repo) => ({
      name: repo.name,
      commit: repo.commit,
    })),
    oracle_files: files.length,
    oracle_repositories: repos.length,
    oracle_symbols: symbols.length,
    dependency_hops: Array.isArray(oracle.dependency_path)
      ? Math.max(0, oracle.dependency_path.length - 1)
      : null,
    recall_at_1: recall(1),
    recall_at_5: recall(5),
    recall_at_10: recall(10),
    oracle_repo_hit: repos.length
      ? repos.every((repo) => run.hits.some((hit) => hit.repo === repo))
      : null,
    oracle_symbol_hit: symbols.length
      ? symbols.every((symbol) => run.hits.some((hit) => hit.symbol === symbol))
      : null,
    task_success: run.success === undefined ? null : Number(run.success),
    tool_calls: run.tool_calls ?? null,
    retrieved_tokens: run.retrieved_tokens ?? null,
    latency_ms: run.latency_ms ?? null,
  };
}
