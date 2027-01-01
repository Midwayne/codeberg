//! Handlers for `GET`/`POST /api/learning/evaluations` and `GET /api/learning/evaluations/:id`.

use super::http_util::{api_error, json_status, read_json_body, DEFAULT_BODY_LIMIT};
use super::hub::ProjectContext;
use super::learning::{
    blocking_json, blocking_optional, map_learning_error, require_learning_write,
};
use crate::web::text;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use codeberg_d::local_views::learning::{read_evaluation_report, read_evaluations_dashboard};
use codeberg_learning::learning::{
    DatasetBucket, EnqueueOptions, EvaluationCandidateOutput, EvaluationConfiguration,
    EvaluationModel, JobKind, RetrievalHit,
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
        Ok(settings) if settings.enabled && settings.evals => {}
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

    let candidate_model = body
        .get("candidate_model")
        .and_then(Value::as_str)
        .unwrap_or("configured")
        .to_owned();
    let judge_model = body
        .get("judge_model")
        .and_then(Value::as_str)
        .map(str::to_owned);

    let config = EvaluationConfiguration {
        candidate: EvaluationModel {
            key: candidate_model.clone(),
            model: candidate_model,
            effort: "default".to_owned(),
            context_window: 128_000,
        },
        judge: judge_model.map(|model| EvaluationModel {
            key: model.clone(),
            model,
            effort: "default".to_owned(),
            context_window: 128_000,
        }),
    };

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

    let result = ctx
        .learning
        .evals
        .run_example(
            &example,
            config,
            Vec::new(),
            candidate,
            ctx.learning.judge_provider(),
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

            let job = learning.queue.enqueue(
                JobKind::EvaluateOutput,
                &row.id,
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
        Ok(Ok(payload)) => json_status(StatusCode::ACCEPTED, payload),
        Ok(Err(err)) => map_learning_error(err),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "evaluation_failed",
            "Could not enqueue evaluation jobs.",
        ),
    }
}
