//! Per-chat FIFO admission queue exposing tail waiters for `stop` and `close`.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

struct QueueMap {
    next_id: u64,
    tails: HashMap<String, (u64, watch::Receiver<bool>)>,
}

pub struct AdmissionSlot {
    state: Arc<Mutex<QueueMap>>,
    chat_id: String,
    token: u64,
    tx: watch::Sender<bool>,
}

impl Drop for AdmissionSlot {
    fn drop(&mut self) {
        self.tx.send_replace(true);
        let mut map = self.state.lock().unwrap_or_else(|e| e.into_inner());

        if let Some((current, _)) = map.tails.get(&self.chat_id) {
            if *current == self.token {
                map.tails.remove(&self.chat_id);
            }
        }
    }
}

pub struct ChatAdmissionQueue {
    state: Arc<Mutex<QueueMap>>,
}

impl ChatAdmissionQueue {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(QueueMap {
                next_id: 1,
                tails: HashMap::new(),
            })),
        }
    }

    pub fn is_busy(&self) -> bool {
        !self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tails
            .is_empty()
    }

    pub async fn acquire(&self, chat_id: &str) -> AdmissionSlot {
        let (prev, slot) = {
            let mut map = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let token = map.next_id;
            map.next_id = map.next_id.wrapping_add(1);

            let (tx, rx) = watch::channel(false);
            let prev = map
                .tails
                .insert(chat_id.to_owned(), (token, rx))
                .map(|(_, rx)| rx);

            let slot = AdmissionSlot {
                state: Arc::clone(&self.state),
                chat_id: chat_id.to_owned(),
                token,
                tx,
            };

            (prev, slot)
        };

        if let Some(mut prior) = prev {
            let _ = prior.wait_for(|done| *done).await;
        }

        slot
    }

    pub async fn wait_for(&self, chat_id: &str) {
        let tail = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tails
            .get(chat_id)
            .map(|(_, rx)| rx.clone());

        if let Some(mut rx) = tail {
            let _ = rx.wait_for(|done| *done).await;
        }
    }

    pub async fn wait_all(&self) {
        let tails: Vec<watch::Receiver<bool>> = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tails
            .values()
            .map(|(_, rx)| rx.clone())
            .collect();

        for mut rx in tails {
            let _ = rx.wait_for(|done| *done).await;
        }
    }
}

impl Default for ChatAdmissionQueue {
    fn default() -> Self {
        Self::new()
    }
}
