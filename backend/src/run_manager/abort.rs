//! First-write-wins abort signaling matching JavaScript AbortController semantics.
use std::sync::Mutex;
use tokio::sync::watch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AbortReason {
    Stop,
    Shutdown,
    Error(String),
}

impl AbortReason {
    pub fn message(&self) -> &str {
        match self {
            Self::Stop => "stop",
            Self::Shutdown => "shutdown",
            Self::Error(reason) => reason.as_str(),
        }
    }
}

pub struct AbortController {
    state: Mutex<Option<AbortReason>>,
    tx: watch::Sender<Option<AbortReason>>,
}

impl AbortController {
    pub fn new() -> Self {
        let (tx, _) = watch::channel(None);

        Self {
            state: Mutex::new(None),
            tx,
        }
    }

    pub fn signal(&self) -> AbortSignal {
        AbortSignal {
            rx: self.tx.subscribe(),
        }
    }

    pub fn abort(&self, reason: AbortReason) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return false;
        }

        *guard = Some(reason.clone());
        self.tx.send_replace(Some(reason));

        true
    }

    pub fn is_aborted(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn reason(&self) -> Option<AbortReason> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Default for AbortController {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct AbortSignal {
    rx: watch::Receiver<Option<AbortReason>>,
}

impl AbortSignal {
    pub fn is_aborted(&self) -> bool {
        self.rx.borrow().is_some()
    }

    pub fn reason(&self) -> Option<AbortReason> {
        self.rx.borrow().clone()
    }

    pub async fn cancelled(&mut self) -> AbortReason {
        if let Some(reason) = self.reason() {
            return reason;
        }

        while self.rx.changed().await.is_ok() {
            if let Some(reason) = self.rx.borrow_and_update().clone() {
                return reason;
            }
        }

        self.reason()
            .unwrap_or_else(|| AbortReason::Error("abort channel closed".into()))
    }
}
