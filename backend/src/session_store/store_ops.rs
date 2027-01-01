//! Convenience metadata, pin, rename, retitle, and removal operations on `SessionStore`.
use super::error::{is_valid_message_id, normalize_session_title, SessionError};
use super::types::{ModelSelection, SessionMeta, SessionPatch, SessionRecord};
use super::SessionStore;

impl SessionStore {
    pub async fn rename(
        &self,
        id: &str,
        title: &str,
    ) -> Result<Option<SessionRecord>, SessionError> {
        let Some(clean) = normalize_session_title(title) else {
            return Err(SessionError::InvalidTitle(
                "session title must be 1..=200 non-whitespace characters".to_owned(),
            ));
        };

        self.patch(
            id,
            SessionPatch {
                title: Some(clean),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn set_flags(
        &self,
        id: &str,
        pinned: Option<bool>,
        archived: Option<bool>,
    ) -> Result<Option<SessionRecord>, SessionError> {
        self.patch(
            id,
            SessionPatch {
                pinned,
                archived,
                ..Default::default()
            },
        )
        .await
    }

    pub async fn set_model(
        &self,
        id: &str,
        model: Option<ModelSelection>,
    ) -> Result<Option<SessionRecord>, SessionError> {
        self.patch(
            id,
            SessionPatch {
                model: Some(model),
                ..Default::default()
            },
        )
        .await
    }

    pub async fn mark_read(&self, id: &str) -> Result<Option<SessionRecord>, SessionError> {
        self.patch(
            id,
            SessionPatch {
                read: true,
                ..Default::default()
            },
        )
        .await
    }

    pub async fn set_message_pin(
        &self,
        id: &str,
        message_id: &str,
        pinned: bool,
    ) -> Result<Option<Vec<String>>, SessionError> {
        if !is_valid_message_id(message_id) {
            return Err(SessionError::InvalidMessageId(
                "message id must be 1..=200 characters".to_owned(),
            ));
        }

        let id = id.to_owned();
        let message_id = message_id.to_owned();

        self.run_serialized(move |backend| backend.set_message_pin(&id, &message_id, pinned))
            .await
    }

    pub async fn retitle(
        &self,
        id: &str,
        title: &str,
        run_id: &str,
        questions: &str,
    ) -> Result<Option<SessionRecord>, SessionError> {
        let id = id.to_owned();
        let title = title.to_owned();
        let run_id = run_id.to_owned();
        let questions = questions.to_owned();

        self.run_serialized(move |backend| backend.retitle(&id, &title, &run_id, &questions))
            .await
    }

    pub async fn remove(&self, id: &str) -> Result<(), SessionError> {
        self.remove_checked(id, None).await
    }

    pub async fn remove_checked(
        &self,
        id: &str,
        expected_revision: Option<&str>,
    ) -> Result<(), SessionError> {
        let id = id.to_owned();
        let expected = expected_revision.map(str::to_owned);

        self.run_serialized(move |backend| backend.remove(&id, expected.as_deref()))
            .await
    }

    pub async fn remove_older(
        &self,
        id: &str,
        cutoff_ms: i64,
    ) -> Result<Option<u64>, SessionError> {
        let id = id.to_owned();
        self.run_serialized(move |backend| backend.remove_older(&id, cutoff_ms))
            .await
    }

    pub async fn has_saved_run(&self, meta: &SessionMeta) -> Result<bool, SessionError> {
        let meta = meta.clone();
        self.run_blocking(move |backend| backend.has_saved_run(&meta))
            .await
    }

    pub async fn remember_saved_run(&self, meta: &SessionMeta) -> Result<(), SessionError> {
        let meta = meta.clone();
        self.run_serialized(move |backend| backend.remember_saved_run(&meta))
            .await
    }
}
