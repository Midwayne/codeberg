//! Retrieval recall@k and complexity-bucket metrics matching `agent/src/core/learning/metrics.ts`.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::dataset_types::{DatasetExample, DatasetKind};
use super::eval_types::{
    ComplexityBucket, EvalRepoCommit, RetrievalReport, RetrievalRun, RetrievalScore,
};

/// Computes recall@1/5/10, oracle repo/symbol hits, and complexity buckets for retrieval evals.
pub fn score_retrieval_runs(evals: &[DatasetExample], runs: &[RetrievalRun]) -> RetrievalReport {
    let by_id: HashMap<&str, &RetrievalRun> =
        runs.iter().map(|run| (run.eval_id.as_str(), run)).collect();

    let retrieval_evals: Vec<&DatasetExample> = evals
        .iter()
        .filter(|example| example.kind == DatasetKind::Retrieval)
        .collect();

    let results: Vec<RetrievalScore> = retrieval_evals
        .iter()
        .filter_map(|example| {
            let run = by_id.get(example.id.as_str())?;
            Some(score_single_retrieval(example, run))
        })
        .collect();

    let mut groups: BTreeMap<String, Vec<&RetrievalScore>> = BTreeMap::new();

    for row in &results {
        groups.entry(complexity_bucket(row)).or_default().push(row);
    }

    let mut summary = BTreeMap::new();
    summary.insert(
        "recall_at_1".into(),
        average_opt(&results, |r| r.recall_at_1),
    );
    summary.insert(
        "recall_at_5".into(),
        average_opt(&results, |r| r.recall_at_5),
    );
    summary.insert(
        "recall_at_10".into(),
        average_opt(&results, |r| r.recall_at_10),
    );
    summary.insert(
        "task_success".into(),
        average_opt(&results, |r| r.task_success),
    );
    summary.insert("tool_calls".into(), average_opt(&results, |r| r.tool_calls));
    summary.insert(
        "retrieved_tokens".into(),
        average_opt(&results, |r| r.retrieved_tokens),
    );
    summary.insert("latency_ms".into(), average_opt(&results, |r| r.latency_ms));

    let by_complexity = groups
        .into_iter()
        .map(|(key, rows)| {
            let bucket = ComplexityBucket {
                count: rows.len(),
                recall_at_5: average_refs(&rows, |r| r.recall_at_5),
                task_success: average_refs(&rows, |r| r.task_success),
                tool_calls: average_refs(&rows, |r| r.tool_calls),
            };
            (key, bucket)
        })
        .collect();

    RetrievalReport {
        evaluated: results.len(),
        missing: retrieval_evals.len().saturating_sub(results.len()),
        results,
        summary,
        by_complexity,
    }
}

fn score_single_retrieval(example: &DatasetExample, run: &RetrievalRun) -> RetrievalScore {
    let oracle = example.review.as_ref().and_then(|r| r.oracle.as_ref());
    let files = oracle_strings(oracle, "files");
    let repos = oracle_strings(oracle, "repositories");
    let symbols = oracle_strings(oracle, "symbols");
    let dependency_hops = oracle
        .and_then(|o| o.get("dependency_path"))
        .and_then(Value::as_array)
        .map(|arr| arr.len().saturating_sub(1));

    let recall = |k: usize| -> Option<f64> {
        if files.is_empty() {
            return None;
        }

        let top = &run.hits[..run.hits.len().min(k)];
        let hits = files
            .iter()
            .filter(|file| top.iter().any(|h| h.path.as_deref() == Some(file.as_str())))
            .count();

        Some(hits as f64 / files.len() as f64)
    };

    let repo_hit = (!repos.is_empty()).then(|| {
        repos.iter().all(|repo| {
            run.hits
                .iter()
                .any(|h| h.repo.as_deref() == Some(repo.as_str()))
        })
    });

    let symbol_hit = (!symbols.is_empty()).then(|| {
        symbols.iter().all(|sym| {
            run.hits
                .iter()
                .any(|h| h.symbol.as_deref() == Some(sym.as_str()))
        })
    });

    let repository_commits = example
        .repositories
        .iter()
        .map(|repo| EvalRepoCommit {
            name: repo.name.clone(),
            commit: repo.commit.clone(),
        })
        .collect();

    RetrievalScore {
        eval_id: example.id.clone(),
        source_interaction_id: example.source_interaction_id.clone(),
        repository_commits,
        oracle_files: files.len(),
        oracle_repositories: repos.len(),
        oracle_symbols: symbols.len(),
        dependency_hops,
        recall_at_1: recall(1),
        recall_at_5: recall(5),
        recall_at_10: recall(10),
        oracle_repo_hit: repo_hit,
        oracle_symbol_hit: symbol_hit,
        task_success: run.success.map(|flag| if flag { 1.0 } else { 0.0 }),
        tool_calls: run.tool_calls,
        retrieved_tokens: run.retrieved_tokens,
        latency_ms: run.latency_ms,
    }
}

fn oracle_strings(oracle: Option<&Value>, key: &str) -> Vec<String> {
    oracle
        .and_then(|o| o.get(key))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn complexity_bucket(row: &RetrievalScore) -> String {
    let repos = match row.oracle_repositories {
        0 => "unknown-repo",
        1 => "single-repo",
        _ => "multi-repo",
    };
    let files = match row.oracle_files {
        0 => "unknown-file",
        1 => "single-file",
        _ => "multi-file",
    };
    let path = match row.dependency_hops {
        None => "unknown-path",
        Some(0..=1) => "short-path",
        Some(_) => "multi-hop",
    };

    format!("{repos}/{files}/{path}")
}

fn average_opt(rows: &[RetrievalScore], f: impl Fn(&RetrievalScore) -> Option<f64>) -> Option<f64> {
    let vals: Vec<f64> = rows.iter().filter_map(f).collect();
    (!vals.is_empty()).then(|| vals.iter().sum::<f64>() / vals.len() as f64)
}

fn average_refs(
    rows: &[&RetrievalScore],
    f: impl Fn(&RetrievalScore) -> Option<f64>,
) -> Option<f64> {
    let vals: Vec<f64> = rows.iter().filter_map(|r| f(r)).collect();
    (!vals.is_empty()).then(|| vals.iter().sum::<f64>() / vals.len() as f64)
}
