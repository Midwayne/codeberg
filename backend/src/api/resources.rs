use super::{Result, INVALID};
use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc};
use std::{
    collections::{HashSet, VecDeque},
    path::Path,
    sync::{mpsc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use sysinfo::{Disks, Pid, ProcessesToUpdate, System};

#[derive(Default)]
struct History {
    clients: HashMap<Pid, Option<u64>>,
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

fn disk(home: &Path) -> Value {
    let disks = Disks::new_with_refreshed_list();
    let Some(volume) = disks
        .iter()
        .filter(|d| home.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
    else {
        return Value::Null;
    };
    let size: u64 = ignore::WalkBuilder::new(home)
        .standard_filters(false)
        .build()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    json!({"sampledAt":timestamp(),"codebergBytes":size,"totalBytes":volume.total_space(),"availableBytes":volume.available_space()})
}

impl History {
    fn sample(&mut self, system: &System, disk: &Value) {
        let daemon = Pid::from_u32(std::process::id());
        let mut selected = HashSet::from([daemon]);
        self.clients.retain(|pid, start| {
            let Some(p) = system.process(*pid) else {
                return false;
            };
            if !matches!(p.name().to_str(), Some("node" | "nodejs" | "codeberg-web"))
                || start.is_some_and(|v| v != p.start_time())
            {
                return false;
            }
            *start = Some(p.start_time());
            selected.insert(*pid);
            true
        });
        let mut scope = if self.clients.is_empty() {
            "daemon-process-tree"
        } else {
            "web-and-daemon"
        };
        if let Some(parent) = system
            .process(daemon)
            .and_then(|p| p.parent())
            .and_then(|pid| system.process(pid))
        {
            if parent.name() == "codeberg" {
                selected.insert(parent.pid());
                scope = "managed-stack"
            }
        }
        loop {
            let count = selected.len();
            for p in system.processes().values() {
                if p.parent().is_some_and(|pid| selected.contains(&pid)) {
                    selected.insert(p.pid());
                }
            }
            if selected.len() == count {
                break;
            }
        }
        let mut processes = vec![];
        let mut usage = 0.0;
        let mut memory = 0;
        for pid in selected {
            if let Some(p) = system.process(pid) {
                usage += p.cpu_usage();
                memory += p.memory();
                processes.push(json!({"pid":pid.as_u32(),"name":p.name().to_string_lossy(),"cpuPercent":p.cpu_usage(),"memoryBytes":p.memory()}));
            }
        }
        let cores = system.cpus().len().max(1);
        let now = timestamp();
        let point = json!({"timestamp":now,"scope":scope,"disk":disk,"processes":[],
 "cpu":{"cores":cores,"corePercent":usage,"usedPercent":usage/cores as f32},
 "memory":{"totalBytes":system.total_memory(),"usedBytes":memory}});
        self.points
            .retain(|p| p["timestamp"].as_u64().unwrap() > now.saturating_sub(3600000));
        if self.points.len() == 360 {
            self.points.pop_front();
        }
        self.points.push_back(point.clone());
        self.current = point;
        self.current["processes"] = Value::Array(processes);
    }
}

async fn usage(
    State(c): State<Arc<Collector>>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let after = params
        .get("after")
        .map_or(Ok(0), |s| s.parse::<u64>())
        .map_err(|_| INVALID)?;
    let h = c.history.lock().unwrap();
    let latest = h.current["timestamp"].as_u64().unwrap_or_default();
    let points: Vec<_> = h
        .points
        .iter()
        .filter(|v| after > latest || v["timestamp"].as_u64().unwrap() > after)
        .collect();
    Ok(Json(
        json!({"collector":"daemon","collectorId":c.id,"current":h.current,"history":points,"sampleIntervalMs":10000,"diskIntervalMs":300000,"retentionMs":3600000}),
    ))
}

async fn register(State(c): State<Arc<Collector>>, body: Bytes) -> Result<StatusCode> {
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
    let mut h = c.history.lock().unwrap();
    let pid = Pid::from_u32(pid);
    if h.clients.len() >= 32 && !h.clients.contains_key(&pid) {
        return Err(INVALID);
    }
    h.clients.entry(pid).or_default();
    let _ = c.signal.try_send(());
    Ok(StatusCode::ACCEPTED)
}

pub fn monitor(router: Router, home: &Path) -> std::io::Result<Router> {
    let (signal, rx) = mpsc::sync_channel(1);
    let history = Arc::new(Mutex::new(History::default()));
    let c = Arc::new(Collector {
        history: history.clone(),
        signal,
        id: format!("{}:{}", std::process::id(), timestamp()),
    });
    let home = home.to_owned();
    std::thread::Builder::new()
        .name("codeberg-monitor".into())
        .spawn(move || {
            let mut system = System::new();
            system.refresh_cpu_all();
            system.refresh_memory();
            let mut volume = Value::Null;
            let mut refresh = true;
            let mut last_scan = Instant::now();
            loop {
                if refresh || last_scan.elapsed() >= Duration::from_secs(300) {
                    volume = disk(&home);
                    last_scan = Instant::now();
                }
                system.refresh_processes(ProcessesToUpdate::All, true);
                history.lock().unwrap().sample(&system, &volume);
                match rx.recv_timeout(Duration::from_secs(10)) {
                    Ok(()) => refresh = true,
                    Err(mpsc::RecvTimeoutError::Timeout) => refresh = false,
                    Err(_) => return,
                }
            }
        })?;
    let resources = Router::new()
        .route("/resources", get(usage))
        .route("/resources/clients", post(register))
        .route(
            "/resources/refresh",
            post(|State(c): State<Arc<Collector>>| async move {
                let _ = c.signal.try_send(());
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
        .with_state(c);
    Ok(router.merge(resources))
}

#[cfg(test)]
mod tests {
    use super::*;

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
