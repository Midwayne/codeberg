//! `ScheduleDispatcher` adapter over `ProjectRuns` and `SessionStore`.
use codeberg_d::run_manager::{AbortReason, ProjectRuns, RunHandle, RunInput, RunStatus};
use codeberg_d::schedules::{
    AdmitOutcome, BoxFuture, DispatchRequest, RunOutcomeStatus, RunSnapshot, ScheduleDispatcher,
    ScheduleError, ToolOutcome,
};
use codeberg_d::session_store::SessionStore;
use std::sync::Arc;

/// Bridges `schedules::ScheduleDispatcher` onto `ProjectRuns` and `SessionStore`.
pub(crate) struct RunsScheduleDispatcher {
    runs: Arc<ProjectRuns>,
    store: SessionStore,
}

impl RunsScheduleDispatcher {
    pub(crate) fn new(runs: Arc<ProjectRuns>, store: SessionStore) -> Self {
        Self { runs, store }
    }
}

impl ScheduleDispatcher for RunsScheduleDispatcher {
    fn initialize(&self) -> BoxFuture<'_, Result<(), ScheduleError>> {
        Box::pin(async move {
            self.runs
                .initialize()
                .await
                .map_err(|err| ScheduleError::Dispatcher(err.message))
        })
    }

    fn find_request<'a>(
        &'a self,
        chat_id: &'a str,
        request_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<RunSnapshot>, ScheduleError>> {
        Box::pin(async move {
            let run = self
                .runs
                .find_request(chat_id, request_id)
                .await
                .map_err(|err| ScheduleError::Dispatcher(err.message))?;

            Ok(run.map(to_schedule_snapshot))
        })
    }

    fn find_run<'a>(
        &'a self,
        chat_id: &'a str,
        run_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<RunSnapshot>, ScheduleError>> {
        Box::pin(async move {
            let run = self
                .runs
                .find(chat_id, run_id)
                .await
                .map_err(|err| ScheduleError::Dispatcher(err.message))?;

            Ok(run.map(to_schedule_snapshot))
        })
    }

    fn admit<'a>(
        &'a self,
        request: DispatchRequest,
    ) -> BoxFuture<'a, Result<AdmitOutcome, ScheduleError>> {
        Box::pin(async move {
            let Some(session) = self
                .store
                .load(&request.chat_id)
                .await
                .map_err(|err| ScheduleError::Dispatcher(err.to_string()))?
            else {
                return Ok(AdmitOutcome::ChatDeleted);
            };

            let mut messages = session.messages;
            messages.push(request.follow_up_message);

            let input = RunInput {
                chat_id: request.chat_id,
                request_id: request.request_id,
                messages,
                history: None,
                selection: request.selection,
                trigger: None,
            };

            match self.runs.admit(input).await {
                Ok(run) => Ok(AdmitOutcome::Admitted {
                    run_id: run.id().to_owned(),
                }),
                Err(err) if err.status == 409 => Ok(AdmitOutcome::Conflict),
                Err(err) => Err(ScheduleError::Dispatcher(err.message)),
            }
        })
    }

    fn abort_request<'a>(
        &'a self,
        chat_id: &'a str,
        request_id: &'a str,
    ) -> BoxFuture<'a, Result<bool, ScheduleError>> {
        Box::pin(async move {
            if let Some(run) = self.runs.active_request(chat_id, request_id) {
                run.abort(AbortReason::Stop);
                return Ok(true);
            }

            if let Some(run) = self
                .runs
                .find_request(chat_id, request_id)
                .await
                .map_err(|err| ScheduleError::Dispatcher(err.message))?
            {
                if !run.is_settled() {
                    run.abort(AbortReason::Stop);
                    return Ok(true);
                }
            }

            Ok(false)
        })
    }
}

fn to_schedule_snapshot(run: Arc<RunHandle>) -> RunSnapshot {
    let record = run.record();
    let status = match record.status {
        RunStatus::Running => RunOutcomeStatus::Running,
        RunStatus::Completed => RunOutcomeStatus::Completed,
        RunStatus::Stopped => RunOutcomeStatus::Stopped,
        RunStatus::Failed => RunOutcomeStatus::Failed,
        RunStatus::Interrupted => RunOutcomeStatus::Interrupted,
    };

    let tools = run
        .tools()
        .into_iter()
        .filter_map(|item| serde_json::from_value::<ToolOutcome>(item).ok())
        .collect();

    RunSnapshot {
        id: record.id,
        status,
        error: record.error,
        selection: record.selection,
        tools,
    }
}
