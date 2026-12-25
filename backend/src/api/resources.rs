//! HTTP access to bounded resource history and on-demand refreshes.

mod labels;
mod sampler;

use super::{Result, INVALID};
use crate::sync::lock;
use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use sysinfo::Pid;

const SAMPLE_INTERVAL: Duration = Duration::from_secs(10);
const DISK_INTERVAL: Duration = Duration::from_secs(300);
const RETENTION: Duration = Duration::from_secs(3600);
const MAX_POINTS: usize = (RETENTION.as_secs() / SAMPLE_INTERVAL.as_secs()) as usize;

#[derive(Default)]
struct History {
    clients: HashMap<Pid, Option<u64>>,
    // Processes in the previous sample, identified by PID and start time.
    seen: std::collections::HashSet<(Pid, u64)>,
    points: VecDeque<Value>,
    current: Value,
}

struct Collector {
    history: Arc<Mutex<History>>,
    signal: mpsc::SyncSender<()>,
    id: String,
}

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl History {
    fn record(&mut self, now: u64, point: Value, processes: Vec<Value>) {
        let cutoff = now.saturating_sub(RETENTION.as_millis() as u64);
        self.points
            .retain(|point| point["timestamp"].as_u64().unwrap() > cutoff);

        if self.points.len() == MAX_POINTS {
            self.points.pop_front();
        }

        // Only the latest sample carries the full process list.
        self.points.push_back(point.clone());
        self.current = point;
        self.current["processes"] = Value::Array(processes);
    }
}

async fn usage(
    State(collector): State<Arc<Collector>>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let after = params
        .get("after")
        .map_or(Ok(0), |s| s.parse::<u64>())
        .map_err(|_| INVALID)?;

    let history = lock(&collector.history);
    let latest = history.current["timestamp"].as_u64().unwrap_or_default();
    let points: Vec<_> = history
        .points
        .iter()
        .filter(|v| after > latest || v["timestamp"].as_u64().unwrap() > after)
        .collect();

    Ok(Json(json!({
        "collector": "daemon",
        "collectorId": collector.id,
        "current": history.current,
        "history": points,
        "sampleIntervalMs": SAMPLE_INTERVAL.as_millis(),
        "diskIntervalMs": DISK_INTERVAL.as_millis(),
        "retentionMs": RETENTION.as_millis(),
    })))
}

async fn register(State(collector): State<Arc<Collector>>, body: Bytes) -> Result<StatusCode> {
    if body.len() > 1024 {
        return Err(INVALID);
    }

    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Client {
        pid: u32,
    }

    let Client { pid } = serde_json::from_slice(&body).map_err(|_| INVALID)?;
    if pid == 0 || pid == std::process::id() {
        return Err(INVALID);
    }

    let mut history = lock(&collector.history);
    let pid = Pid::from_u32(pid);
    if history.clients.len() >= 32 && !history.clients.contains_key(&pid) {
        return Err(INVALID);
    }

    history.clients.entry(pid).or_default();
    let _ = collector.signal.try_send(());
    Ok(StatusCode::ACCEPTED)
}

pub fn monitor(router: Router, home: &Path) -> std::io::Result<Router> {
    let (signal, rx) = mpsc::sync_channel(1);
    let history = Arc::new(Mutex::new(History::default()));
    let collector = Arc::new(Collector {
        history: history.clone(),
        signal,
        id: format!("{}:{}", std::process::id(), timestamp()),
    });

    let home = home.to_owned();
    std::thread::Builder::new()
        .name("codeberg-monitor".into())
        .spawn(move || sampler::collect(&home, history, rx))?;

    let resources = Router::new()
        .route("/resources", get(usage))
        .route("/resources/clients", post(register))
        .route(
            "/resources/refresh",
            post(|State(collector): State<Arc<Collector>>| async move {
                let _ = collector.signal.try_send(());
                StatusCode::ACCEPTED
            }),
        )
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response
                    .headers_mut()
                    .insert("cache-control", "no-store".parse().unwrap());
                response.headers_mut().insert(
                    "x-codeberg-pid",
                    std::process::id().to_string().parse().unwrap(),
                );
                response
            },
        ))
        .with_state(collector);

    Ok(router.merge(resources))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sysinfo::System;

    #[test]
    fn history_expires_old_samples_and_bounds_rapid_refreshes() {
        let system = System::new();
        let mut history = History::default();
        history.points.push_back(json!({"timestamp":1}));
        history.sample(&system, &Value::Null);
        assert_eq!(history.points.len(), 1);

        for i in 1..=365 {
            history.sample(&system, &json!({"usedBytes":i}));
        }
        assert_eq!(history.points.len(), 360);
        assert_eq!(history.points[0]["disk"]["usedBytes"], 6);
        assert_eq!(history.current["disk"]["usedBytes"], 365);
    }
}
