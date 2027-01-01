//! Handlers for `GET`/`POST /api/learning/evaluations` and `GET /api/learning/evaluations/:id`.

use super::bridges::native_exec::provider::{resolve_role_model, ModelRole};
use super::http_util::{api_error, json_status, read_json_body, DEFAULT_BODY_LIMIT};
use super::hub::ProjectContext;
use super::learning::{
    blocking_json, blocking_optional, map_learning_error, require_learning_write,
    wake_learning_worker,
};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::learning::{read_evaluation_report, read_evaluations_dashboard};
use codeberg_learning::knowledge::capture_repositories;
use codeberg_learning::learning::{
    stable_id, DatasetBucket, EnqueueOptions, EvaluationCandidateOutput, EvaluationConfiguration,
    EvaluationModel, EvaluationTask, JobKind, RepositoryVersion, RetrievalHit,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

pub(super) async fn handle_evaluations(
    ctx: &Arc<ProjectContext>,
    request: Request,
    path: &str,
) -> Response {
    if path == "/api/learning/evaluations" {
        return match *request.method() {
            Method::GET => {
                let root = ctx.learning_dir.clone();
                blocking_json(move || read_evaluations_dashboard(&root)).await
            }
            Method::POST => post_evaluations(ctx, request).await,
            _ => text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
        };
    }

    if *request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    let id = path
        .strip_prefix("/api/learning/evaluations/")
        .unwrap_or_default()
        .to_owned();
    let root = ctx.learning_dir.clone();

    blocking_optional(
        move || read_evaluation_report(&root, &id),
        "evaluation report not found",
    )
    .await
}

async fn post_evaluations(ctx: &Arc<ProjectContext>, request: Request) -> Response {
    if let Err(resp) = require_learning_write(&request, "evaluation changes", true) {
        return resp;
    }

    if !ctx.learning.env_enabled() {
        return text(
            StatusCode::CONFLICT,
            "Learning is paused by CODEBERG_LEARNING_USE.",
        );
    }

    match ctx.learning.settings() {
        Ok(settings) if settings.enabled && settings.datasets && settings.evals => {}
        Ok(_) => {
            return text(
                StatusCode::CONFLICT,
                "Evaluations are paused. Enable them in Settings.",
            );
        }
        Err(err) => return map_learning_error(err),
    }

    let body = match read_json_body(request, DEFAULT_BODY_LIMIT).await {
        Ok(val) => val,
        Err(resp) => return resp,
    };

    if let Some(example_id) = body.get("example_id").and_then(Value::as_str) {
        return run_single_evaluation(ctx, example_id, &body).await;
    }

    enqueue_active_evaluations(ctx, &body).await
}

async fn run_single_evaluation(
    ctx: &Arc<ProjectContext>,
    example_id: &str,
    body: &Value,
) -> Response {
    let example_id = example_id.to_owned();
    let learning = Arc::clone(&ctx.learning);
    let found = tokio::task::spawn_blocking(move || {
        let active = learning.datasets.active(DatasetBucket::Eval)?;
        Ok::<_, codeberg_learning::LearningError>(
            active.into_iter().find(|row| row.id == example_id),
        )
    })
    .await;

    let example = match found {
        Ok(Ok(Some(row))) => row,
        Ok(Ok(None)) => return text(StatusCode::NOT_FOUND, "active eval example not found"),
        Ok(Err(err)) => return map_learning_error(err),
        Err(_) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "evaluation_failed",
                "Could not load evaluation example.",
            );
        }
    };

    let config = build_eval_config(ctx, body);
    let repos = capture_sorted_repos(ctx).await;

    let hits: Vec<RetrievalHit> = body
        .get("hits")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let context: Option<Vec<String>> = body
        .get("context")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok());

    let candidate = EvaluationCandidateOutput {
        output: body.get("output").cloned().unwrap_or(Value::Null),
        context,
        hits,
        tool_calls: body.get("tool_calls").and_then(Value::as_f64),
        retrieved_tokens: body.get("retrieved_tokens").and_then(Value::as_f64),
        latency_ms: body.get("latency_ms").and_then(Value::as_f64),
        success: body.get("success").and_then(Value::as_bool),
    };

    let dynamic_judge =
        resolve_role_model(&ctx.home, &ctx.env, &ctx.shared_genai, ModelRole::Judge);
    let judge_pair = dynamic_judge
        .as_ref()
        .map(|resolved| (&resolved.provider, &resolved.target))
        .or_else(|| ctx.learning.judge_provider());

    let result = ctx
        .learning
        .evals
        .run_example(
            &example,
            config,
            repos,
            candidate,
            judge_pair,
            CancellationToken::new(),
        )
        .await;

    match result {
        Ok(report) => json_status(StatusCode::CREATED, report),
        Err(err) => map_learning_error(err),
    }
}

async fn enqueue_active_evaluations(ctx: &Arc<ProjectContext>, body: &Value) -> Response {
    let filter: Option<Vec<String>> = body
        .get("example_ids")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok());

    let config = build_eval_config(ctx, body);
    let repos = capture_sorted_repos(ctx).await;
    let learning = Arc::clone(&ctx.learning);

    let result = tokio::task::spawn_blocking(move || {
        let active = learning.datasets.active(DatasetBucket::Eval)?;
        let mut queued = Vec::new();
        let mut skipped = Vec::new();

        for row in active {
            if filter
                .as_ref()
                .is_some_and(|ids| !ids.iter().any(|id| id == &row.id))
            {
                skipped.push(row.id);
                continue;
            }

            let eval_id = stable_id(
                "evaluation",
                &[
                    "read-only-rag-v1",
                    &serde_json::to_string(&row).unwrap_or_default(),
                    &serde_json::to_string(&config).unwrap_or_default(),
                    &serde_json::to_string(&repos).unwrap_or_default(),
                ],
            );

            let task = EvaluationTask {
                id: eval_id.clone(),
                harness_version: 1,
                example_id: row.id.clone(),
                source_revision: row.source_revision.clone(),
                configuration: config.clone(),
                repositories: repos.clone(),
            };
            learning.evals.save_task(&task)?;

            let job = learning.queue.enqueue(
                JobKind::EvaluateOutput,
                &eval_id,
                EnqueueOptions {
                    requeue_completed: true,
                    source_refresh: false,
                },
            )?;
            queued.push(job);
        }

        Ok::<_, codeberg_learning::LearningError>(json!({ "queued": queued, "skipped": skipped }))
    })
    .await;

    match result {
        Ok(Ok(payload)) => {
            wake_learning_worker(ctx);
            json_status(StatusCode::ACCEPTED, payload)
        }
        Ok(Err(err)) => map_learning_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "evaluation_failed",
            "Could not enqueue evaluation jobs.",
        ),
    }
}

async fn capture_sorted_repos(ctx: &ProjectContext) -> Vec<RepositoryVersion> {
    let mut repos: Vec<RepositoryVersion> = capture_repositories(&ctx.project_roots)
        .await
        .into_iter()
        .map(|repo| RepositoryVersion {
            path: repo.path,
            branch: repo.branch,
            commit: repo.commit,
        })
        .collect();
    repos.sort_by(|a, b| a.path.cmp(&b.path));
    repos
}

fn build_eval_config(ctx: &ProjectContext, body: &Value) -> EvaluationConfiguration {
    let candidate = if let Some(explicit) = body.get("candidate_model").and_then(Value::as_str) {
        EvaluationModel {
            key: explicit.to_owned(),
            model: explicit.to_owned(),
            effort: "default".to_owned(),
            context_window: 128_000,
        }
    } else if let Some(chat) =
        resolve_role_model(&ctx.home, &ctx.env, &ctx.shared_genai, ModelRole::Chat)
    {
        EvaluationModel {
            key: chat.model_key,
            model: chat.model_spec,
            effort: "default".to_owned(),
            context_window: chat.profile.context_window as u32,
        }
    } else {
        EvaluationModel {
            key: "configured".to_owned(),
            model: "configured".to_owned(),
            effort: "default".to_owned(),
            context_window: 128_000,
        }
    };

    let judge = if let Some(explicit) = body.get("judge_model").and_then(Value::as_str) {
        Some(EvaluationModel {
            key: explicit.to_owned(),
            model: explicit.to_owned(),
            effort: "default".to_owned(),
            context_window: 128_000,
        })
    } else {
        resolve_role_model(&ctx.home, &ctx.env, &ctx.shared_genai, ModelRole::Judge).map(|judge| {
            EvaluationModel {
                key: judge.model_key,
                model: judge.model_spec,
                effort: "default".to_owned(),
                context_window: judge.profile.context_window as u32,
            }
        })
    };

    EvaluationConfiguration { candidate, judge }
}
