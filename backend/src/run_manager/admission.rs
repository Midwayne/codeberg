//! Deterministic run identity, request fingerprinting, and pending-admission visibility gating.
use super::journal::RunJournalWriter;
use super::payloads::sha256_hex;
use super::types::{RunError, RunInput, RunRecord, RunSessionHook};
use serde_json::json;
use tokio::sync::watch;

pub use super::queue::ChatAdmissionQueue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionState {
    Pending,
    Admitted,
    Discarded,
}

/// First 32 lowercase hex chars of SHA-256 of `{chat_id}:{request_id}`.
pub fn run_id(chat_id: &str, request_id: &str) -> String {
    let digest = sha256_hex(format!("{chat_id}:{request_id}").as_bytes());

    digest[..32].to_owned()
}

/// Fingerprints the compact request before history expansion, matching Node's `requestFingerprint`.
pub fn request_fingerprint(input: &RunInput) -> Result<String, RunError> {
    let payload = match &input.history {
        Some(history) => json!([&input.messages, &input.trigger, history]),
        None => json!([&input.messages, &input.trigger]),
    };

    let bytes = serde_json::to_vec(&payload)
        .map_err(|error| RunError::internal("fingerprint_error", error.to_string()))?;

    Ok(sha256_hex(&bytes))
}

/// Gates reconnecting readers while initial journal and session saves are in flight (R2-5j).
pub struct AdmissionGate {
    tx: watch::Sender<AdmissionState>,
}

impl AdmissionGate {
    pub fn pending() -> Self {
        let (tx, _) = watch::channel(AdmissionState::Pending);

        Self { tx }
    }

    pub fn admitted() -> Self {
        let (tx, _) = watch::channel(AdmissionState::Admitted);

        Self { tx }
    }

    pub fn state(&self) -> AdmissionState {
        *self.tx.borrow()
    }

    pub fn is_admitted(&self) -> bool {
        self.state() == AdmissionState::Admitted
    }

    pub fn mark_admitted(&self) {
        self.tx.send_replace(AdmissionState::Admitted);
    }

    pub fn mark_discarded(&self) {
        self.tx.send_replace(AdmissionState::Discarded);
    }

    pub async fn wait_admitted(&self) -> bool {
        let mut rx = self.tx.subscribe();
        let current = *rx.borrow_and_update();

        if current != AdmissionState::Pending {
            return current == AdmissionState::Admitted;
        }

        let _ = rx.wait_for(|state| *state != AdmissionState::Pending).await;

        let state = *rx.borrow();
        state == AdmissionState::Admitted
    }
}

/// Persists initial `run.json` and session pointer; discards the journal on failure.
pub async fn persist_admission(
    journal: &RunJournalWriter,
    session_hook: &dyn RunSessionHook,
    record: &mut RunRecord,
) -> Result<(), RunError> {
    let messages = record.messages.clone().unwrap_or_default();

    let result: Result<(), RunError> = async {
        journal.create(record).await?;
        session_hook.on_admission_publish(record, &messages).await?;

        Ok(())
    }
    .await;

    if let Err(error) = result {
        let _ = journal.discard().await;

        return Err(error);
    }

    Ok(())
}
