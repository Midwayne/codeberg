//! Scoped TTL+LRU response cache with SHA-256 request/schema/attachments fingerprinting.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use codeberg_llm::DecisionModelEntry;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::types::{DecisionRequest, DecisionResult};

/// Default entry lifetime matching `agent/src/core/decisions/cache.ts` (60 seconds).
pub const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(60);

/// Default maximum cached entries retained per scope.
pub const DEFAULT_CACHE_MAX_ENTRIES: usize = 32;

/// Default maximum distinct scopes retained before LRU scope eviction.
pub const DEFAULT_CACHE_MAX_SCOPES: usize = 256;

/// Controls whether calls lacking both `run_id` and `chat_id` participate in caching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CacheScopePolicy {
    /// Cache under `run_id` > `chat_id` > `"default"` (standalone friendly).
    #[default]
    RunChatOrDefault,
    /// Only cache when `run_id` or `chat_id` is explicitly set (strict per-run isolation).
    RequireRunOrChat,
}

/// Snapshot of cache hit/miss counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DecisionCacheStats {
    pub hits: u64,
    pub misses: u64,
}

#[derive(Debug, Clone)]
struct CacheEntry {
    expires_at: Instant,
    result: DecisionResult,
}

#[derive(Debug, Default)]
struct CacheInner {
    scopes: HashMap<String, HashMap<String, CacheEntry>>,
    order: HashMap<String, Vec<String>>,
    scope_order: Vec<String>,
    hits: u64,
    misses: u64,
}

/// Thread-safe, per-scope TTL+LRU cache avoiding duplicate decision provider calls.
#[derive(Debug)]
pub struct DecisionCache {
    ttl: Duration,
    max_entries: usize,
    max_scopes: usize,
    policy: CacheScopePolicy,
    inner: Mutex<CacheInner>,
}

impl Default for DecisionCache {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_TTL, DEFAULT_CACHE_MAX_ENTRIES)
    }
}

impl DecisionCache {
    /// Creates a decision cache with `ttl` and per-scope entry limit `max_entries`.
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        Self {
            ttl,
            max_entries: max_entries.max(1),
            max_scopes: DEFAULT_CACHE_MAX_SCOPES,
            policy: CacheScopePolicy::default(),
            inner: Mutex::new(CacheInner::default()),
        }
    }

    /// Overrides the maximum number of live scopes retained before LRU eviction.
    pub fn with_max_scopes(mut self, max_scopes: usize) -> Self {
        self.max_scopes = max_scopes.max(1);
        self
    }

    /// Sets the scoping policy for calls missing `run_id` and `chat_id`.
    pub fn with_scope_policy(mut self, policy: CacheScopePolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Returns the number of currently retained scopes.
    pub fn scope_count(&self) -> usize {
        self.inner
            .lock()
            .expect("decision cache mutex poisoned")
            .scopes
            .len()
    }

    /// Resolves the cache scope key for a call context, or `None` when caching is bypassed.
    pub fn scope_key(&self, run_id: Option<&str>, chat_id: Option<&str>) -> Option<String> {
        if let Some(id) = run_id.filter(|s| !s.is_empty()) {
            return Some(format!("run:{id}"));
        }

        if let Some(id) = chat_id.filter(|s| !s.is_empty()) {
            return Some(format!("chat:{id}"));
        }

        match self.policy {
            CacheScopePolicy::RunChatOrDefault => Some("default".to_owned()),
            CacheScopePolicy::RequireRunOrChat => None,
        }
    }

    /// Looks up a live (unexpired) cached response inside `scope`.
    pub fn get(&self, scope: &str, key: &str) -> Option<DecisionResult> {
        let now = Instant::now();
        let mut inner = self.inner.lock().expect("decision cache mutex poisoned");
        prune_expired(&mut inner, scope, now);

        let hit = inner
            .scopes
            .get(scope)
            .and_then(|map| map.get(key))
            .map(|entry| entry.result.clone());

        if hit.is_some() {
            inner.hits += 1;
            touch_key(&mut inner, scope, key);
            touch_scope(&mut inner, scope);
        } else {
            inner.misses += 1;
        }

        hit
    }

    /// Stores `result` inside `scope`, sweeping expired scopes and enforcing LRU limits.
    pub fn insert(&self, scope: &str, key: &str, result: DecisionResult) {
        let now = Instant::now();
        let expires_at = now + self.ttl;
        let mut inner = self.inner.lock().expect("decision cache mutex poisoned");
        sweep_expired_scopes(&mut inner, now);

        let map = inner.scopes.entry(scope.to_owned()).or_default();
        map.insert(key.to_owned(), CacheEntry { expires_at, result });
        touch_key(&mut inner, scope, key);
        touch_scope(&mut inner, scope);

        while inner
            .scopes
            .get(scope)
            .is_some_and(|m| m.len() > self.max_entries)
        {
            let victim = inner.order.get_mut(scope).and_then(|ord| {
                if ord.is_empty() {
                    None
                } else {
                    Some(ord.remove(0))
                }
            });

            if let Some(id) = victim {
                if let Some(m) = inner.scopes.get_mut(scope) {
                    m.remove(&id);
                }
            } else {
                break;
            }
        }

        evict_excess_scopes(&mut inner, self.max_scopes);
    }

    /// Returns cumulative hit/miss counters.
    pub fn stats(&self) -> DecisionCacheStats {
        let inner = self.inner.lock().expect("decision cache mutex poisoned");

        DecisionCacheStats {
            hits: inner.hits,
            misses: inner.misses,
        }
    }
}

/// Computes a deterministic SHA-256 cache key over model, request, optional schema, and attachments hash.
pub fn decision_fingerprint(
    model: &DecisionModelEntry,
    request: &DecisionRequest,
    response_schema: Option<&Value>,
    attachments_hash: &str,
) -> String {
    let payload = json!({
        "model": {
            "key": model.key,
            "provider": model.provider,
            "model": model.model,
            "api": model.api,
            "endpoint": model.endpoint,
        },
        "request": request,
        "schema": response_schema,
        "attachmentsHash": attachments_hash,
    });

    let serialized = serde_json::to_string(&payload).unwrap_or_default();
    let digest = Sha256::digest(serialized.as_bytes());

    hex::encode(digest)
}

fn sweep_expired_scopes(inner: &mut CacheInner, now: Instant) {
    let scope_names: Vec<String> = inner.scopes.keys().cloned().collect();

    for scope in scope_names {
        prune_expired(inner, &scope, now);
    }
}

fn prune_expired(inner: &mut CacheInner, scope: &str, now: Instant) {
    let Some(map) = inner.scopes.get_mut(scope) else {
        return;
    };

    let expired: Vec<String> = map
        .iter()
        .filter(|(_, entry)| entry.expires_at <= now)
        .map(|(key, _)| key.clone())
        .collect();

    for key in &expired {
        map.remove(key);
    }

    let is_empty = map.is_empty();

    if let Some(ord) = inner.order.get_mut(scope) {
        ord.retain(|key| !expired.contains(key));
    }

    if is_empty {
        remove_scope(inner, scope);
    }
}

fn remove_scope(inner: &mut CacheInner, scope: &str) {
    inner.scopes.remove(scope);
    inner.order.remove(scope);
    inner.scope_order.retain(|existing| existing != scope);
}

fn touch_scope(inner: &mut CacheInner, scope: &str) {
    if let Some(pos) = inner.scope_order.iter().position(|s| s == scope) {
        inner.scope_order.remove(pos);
    }

    inner.scope_order.push(scope.to_owned());
}

fn evict_excess_scopes(inner: &mut CacheInner, max_scopes: usize) {
    while inner.scopes.len() > max_scopes {
        if inner.scope_order.is_empty() {
            break;
        }

        let oldest = inner.scope_order.remove(0);
        inner.scopes.remove(&oldest);
        inner.order.remove(&oldest);
    }
}

fn touch_key(inner: &mut CacheInner, scope: &str, key: &str) {
    let ord = inner.order.entry(scope.to_owned()).or_default();

    if let Some(pos) = ord.iter().position(|existing| existing == key) {
        ord.remove(pos);
    }

    ord.push(key.to_owned());
}
