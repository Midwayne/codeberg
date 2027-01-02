//! Per-chat scoped LRU storage for active and resumable subagent sessions.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use codeberg_llm::Message;
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::roles::SubagentRole;

/// Maximum subagent sessions retained in memory per chat scope.
pub const DEFAULT_MAX_SESSIONS_PER_CHAT: usize = 128;

/// Maximum chat scopes retained in memory simultaneously.
pub const DEFAULT_MAX_CHAT_SCOPES: usize = 32;

/// One subagent's identity, depth, and accumulated conversation history.
#[derive(Debug, Clone)]
pub struct SubagentSession {
    pub id: String,
    pub role: SubagentRole,
    pub description: String,
    pub messages: Vec<Message>,
    pub busy: bool,
    pub depth: usize,
}

#[derive(Debug)]
struct StoreInner {
    sessions: HashMap<String, SubagentSession>,
    order: Vec<String>,
    capacity: usize,
}

impl StoreInner {
    fn touch(&mut self, id: &str) {
        if let Some(pos) = self.order.iter().position(|existing| existing == id) {
            self.order.remove(pos);
        }

        self.order.push(id.to_owned());
    }

    fn evict_idle(&mut self) {
        while self.sessions.len() > self.capacity {
            let Some(pos) = self
                .order
                .iter()
                .position(|id| self.sessions.get(id).is_some_and(|s| !s.busy))
            else {
                break;
            };

            let victim = self.order.remove(pos);
            self.sessions.remove(&victim);
        }
    }
}

/// Thread-safe, LRU-bounded in-memory store for subagent sessions within one chat.
#[derive(Debug)]
pub struct SubagentStore {
    inner: Mutex<StoreInner>,
}

impl SubagentStore {
    /// Creates a store retaining at most `capacity` idle sessions.
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(StoreInner {
                sessions: HashMap::new(),
                order: Vec::new(),
                capacity: capacity.max(1),
            }),
        }
    }

    /// Creates a new session with an unguessable `sa_<16 hex>` identifier.
    pub fn create(&self, role: SubagentRole, description: String, depth: usize) -> SubagentSession {
        let hex = Uuid::new_v4().simple().to_string();
        let session = SubagentSession {
            id: format!("sa_{}", &hex[..16]),
            role,
            description,
            messages: Vec::new(),
            busy: false,
            depth,
        };

        let mut inner = self.inner.lock().expect("subagent store mutex poisoned");
        inner.sessions.insert(session.id.clone(), session.clone());
        inner.touch(&session.id);
        inner.evict_idle();

        session
    }

    /// Inserts a transcript-restored session unless an in-memory copy already exists.
    pub fn adopt(&self, session: SubagentSession) -> SubagentSession {
        let mut inner = self.inner.lock().expect("subagent store mutex poisoned");

        if let Some(existing) = inner.sessions.get(&session.id).cloned() {
            inner.touch(&existing.id);
            return existing;
        }

        inner.sessions.insert(session.id.clone(), session.clone());
        inner.touch(&session.id);
        inner.evict_idle();

        session
    }

    /// Fetches a session by ID and marks it recently used.
    pub fn get(&self, id: &str) -> Option<SubagentSession> {
        let mut inner = self.inner.lock().expect("subagent store mutex poisoned");
        let session = inner.sessions.get(id).cloned()?;
        inner.touch(id);

        Some(session)
    }

    /// Atomically updates a session in place using `update`.
    pub fn update<R>(&self, id: &str, update: impl FnOnce(&mut SubagentSession) -> R) -> Option<R> {
        let mut inner = self.inner.lock().expect("subagent store mutex poisoned");
        let session = inner.sessions.get_mut(id)?;
        let out = update(session);
        inner.touch(id);

        Some(out)
    }
}

/// Per-chat session store and concurrency semaphore.
#[derive(Debug, Clone)]
pub struct SubagentChatScope {
    pub store: Arc<SubagentStore>,
    pub gate: Arc<Semaphore>,
}

#[derive(Debug)]
struct ScopesInner {
    scopes: HashMap<String, SubagentChatScope>,
    order: Vec<String>,
    concurrency: usize,
    capacity: usize,
}

/// Keeps subagent sessions and concurrency slots isolated per chat ID.
#[derive(Debug)]
pub struct SubagentScopes {
    inner: Mutex<ScopesInner>,
}

impl SubagentScopes {
    /// Creates a scope map where each chat may run up to `concurrency` subagents at once.
    pub fn new(concurrency: usize, capacity: usize) -> Self {
        Self {
            inner: Mutex::new(ScopesInner {
                scopes: HashMap::new(),
                order: Vec::new(),
                concurrency: concurrency.max(1),
                capacity: capacity.max(1),
            }),
        }
    }

    /// Returns the scope for `chat_id` (or `""` when unchat-scoped), evicting idle scopes.
    pub fn for_chat(&self, chat_id: Option<&str>) -> SubagentChatScope {
        let key = chat_id.unwrap_or("").to_owned();
        let mut inner = self.inner.lock().expect("subagent scopes mutex poisoned");

        let scope = inner.scopes.get(&key).cloned().unwrap_or_else(|| {
            let created = SubagentChatScope {
                store: Arc::new(SubagentStore::new(DEFAULT_MAX_SESSIONS_PER_CHAT)),
                gate: Arc::new(Semaphore::new(inner.concurrency)),
            };
            inner.scopes.insert(key.clone(), created.clone());
            created
        });

        if let Some(pos) = inner.order.iter().position(|existing| existing == &key) {
            inner.order.remove(pos);
        }

        inner.order.push(key.clone());

        while inner.scopes.len() > inner.capacity {
            let max_permits = inner.concurrency;
            let Some(pos) = inner.order.iter().position(|other_key| {
                other_key != &key
                    && inner
                        .scopes
                        .get(other_key)
                        .is_some_and(|s| s.gate.available_permits() == max_permits)
            }) else {
                break;
            };

            let victim = inner.order.remove(pos);
            inner.scopes.remove(&victim);
        }

        scope
    }
}
