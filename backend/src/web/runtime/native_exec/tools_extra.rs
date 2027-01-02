//! Native tool executors for Knowledge search and per-chat durable schedules.

use std::sync::Arc;

use async_trait::async_trait;
use codeberg_agent::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use codeberg_d::schedules::{ProjectScheduler, ScheduleInput, ScheduleOwner};
use codeberg_learning::knowledge::{capture_repositories, search_knowledge, KnowledgeEngine};
use codeberg_learning::learning::LearningRuntime;
use serde_json::{json, Value};

/// Registers `search_knowledge` backed by `KnowledgeEngine` and `LearningRuntime`.
pub(crate) fn register_knowledge_tool(
    registry: &mut ToolRegistry,
    knowledge: Arc<KnowledgeEngine>,
    learning: Arc<LearningRuntime>,
) {
    registry.register(Arc::new(SearchKnowledgeTool {
        knowledge,
        learning,
    }));
}

struct SearchKnowledgeTool {
    knowledge: Arc<KnowledgeEngine>,
    learning: Arc<LearningRuntime>,
}

#[async_trait]
impl ToolExecutor for SearchKnowledgeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "search_knowledge".to_owned(),
            description: "Search distilled codebase knowledge whose tracked source files, \
                repository commits and feedback revisions are current at read time. Stale and \
                unverified records are excluded. Confirm claims against current source before \
                relying on them."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["query"],
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "number", "description": "maximum results (default 10)" }
                }
            }),
            read_only: true,
            title: Some("Search knowledge".to_owned()),
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        let Some(query) = args.get("query").and_then(Value::as_str) else {
            return ToolOutcome::error("invalid_args", "query string is required.");
        };

        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 50) as usize)
            .unwrap_or(10);

        let Ok(settings) = self.learning.settings() else {
            return ToolOutcome::ok(json!([]));
        };

        if !self.learning.env_enabled()
            || !settings.enabled
            || !settings.knowledge
            || !settings.knowledge_recall
        {
            return ToolOutcome::ok(json!([]));
        }

        let repos = capture_repositories(self.knowledge.project_roots()).await;

        match search_knowledge(
            self.knowledge.store(),
            &repos,
            query,
            limit,
            &settings,
            false,
        )
        .await
        {
            Ok(hits) => {
                let items: Vec<Value> = hits
                    .into_iter()
                    .map(|hit| {
                        json!({
                            "score": hit.score,
                            "artifact": hit.artifact,
                        })
                    })
                    .collect();
                ToolOutcome::ok(Value::Array(items))
            }
            Err(err) => ToolOutcome::error(err.code(), err.to_string()),
        }
    }
}

/// Registers `schedule_run`, `list_scheduled_runs`, and `cancel_scheduled_run`.
pub(crate) fn register_schedule_tools(
    registry: &mut ToolRegistry,
    scheduler: Arc<ProjectScheduler>,
    chat_id: &str,
    run_id: &str,
    selection: Option<Value>,
) {
    registry.register(Arc::new(ScheduleRunTool {
        scheduler: Arc::clone(&scheduler),
        chat_id: chat_id.to_owned(),
        run_id: run_id.to_owned(),
        selection,
    }));
    registry.register(Arc::new(ListScheduledRunsTool {
        scheduler: Arc::clone(&scheduler),
        chat_id: chat_id.to_owned(),
    }));
    registry.register(Arc::new(CancelScheduledRunTool {
        scheduler,
        chat_id: chat_id.to_owned(),
    }));
}

struct ScheduleRunTool {
    scheduler: Arc<ProjectScheduler>,
    chat_id: String,
    run_id: String,
    selection: Option<Value>,
}

#[async_trait]
impl ToolExecutor for ScheduleRunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "schedule_run".to_owned(),
            description: "Schedule a requested follow-up in this chat. Supply exactly one of \
                run_at (ISO timestamp with timezone), delay_seconds, or after_tool_call_id. \
                Optional every_seconds repeats time-based schedules at intervals of at least 60s."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["prompt"],
                "properties": {
                    "prompt": { "type": "string", "minLength": 1, "maxLength": 16000 },
                    "run_at": { "type": "string", "description": "Future ISO 8601 timestamp with Z or explicit offset." },
                    "delay_seconds": { "type": "number", "exclusiveMinimum": 0 },
                    "every_seconds": { "type": "number", "minimum": 60 },
                    "after_tool_call_id": { "type": "string", "minLength": 1, "maxLength": 256 }
                }
            }),
            read_only: false,
            title: Some("Schedule follow-up".to_owned()),
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        let input: ScheduleInput = match serde_json::from_value(args) {
            Ok(val) => val,
            Err(err) => return ToolOutcome::error("invalid_schedule", err.to_string()),
        };

        let owner = ScheduleOwner {
            chat_id: self.chat_id.clone(),
            source_run_id: self.run_id.clone(),
            selection: self.selection.clone(),
        };

        match self.scheduler.create_now(owner, input).await {
            Ok(job) => {
                self.scheduler.start().await;
                ToolOutcome::ok(serde_json::to_value(job).unwrap_or(Value::Null))
            }
            Err(err) => ToolOutcome::error("schedule_error", err.to_string()),
        }
    }
}

struct ListScheduledRunsTool {
    scheduler: Arc<ProjectScheduler>,
    chat_id: String,
}

#[async_trait]
impl ToolExecutor for ListScheduledRunsTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "list_scheduled_runs".to_owned(),
            description:
                "List this chat's schedules, their status, next due time, last run and errors."
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {}
            }),
            read_only: true,
            title: Some("List scheduled runs".to_owned()),
        }
    }

    async fn execute(&self, _args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        match self.scheduler.list(&self.chat_id).await {
            Ok(jobs) => ToolOutcome::ok(serde_json::to_value(jobs).unwrap_or_else(|_| json!([]))),
            Err(err) => ToolOutcome::error("schedule_error", err.to_string()),
        }
    }
}

struct CancelScheduledRunTool {
    scheduler: Arc<ProjectScheduler>,
    chat_id: String,
}

#[async_trait]
impl ToolExecutor for CancelScheduledRunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "cancel_scheduled_run".to_owned(),
            description: "Cancel a schedule in this chat, preventing future occurrences."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }),
            read_only: false,
            title: Some("Cancel scheduled run".to_owned()),
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        let Some(id) = args.get("id").and_then(Value::as_str) else {
            return ToolOutcome::error("invalid_schedule", "id string is required.");
        };

        match self.scheduler.cancel_and_abort(&self.chat_id, id).await {
            Ok((job, _)) => ToolOutcome::ok(serde_json::to_value(job).unwrap_or(Value::Null)),
            Err(err) => ToolOutcome::error("schedule_error", err.to_string()),
        }
    }
}
