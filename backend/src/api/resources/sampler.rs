use super::{timestamp, History, DISK_INTERVAL, SAMPLE_INTERVAL};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;
use sysinfo::{Disks, Pid, ProcessesToUpdate, System};

pub(super) fn collect(home: &Path, history: Arc<Mutex<History>>, events: mpsc::Receiver<()>) {
    let mut system = System::new();
    system.refresh_cpu_all();
    system.refresh_memory();

    let mut volume = Value::Null;
    let mut refresh = true;
    let mut last_scan = Instant::now();

    loop {
        if refresh || last_scan.elapsed() >= DISK_INTERVAL {
            volume = disk(home);
            last_scan = Instant::now();
        }

        system.refresh_processes(ProcessesToUpdate::All, true);
        history.lock().unwrap().sample(&system, &volume);

        refresh = match events.recv_timeout(SAMPLE_INTERVAL) {
            Ok(()) => true,
            Err(mpsc::RecvTimeoutError::Timeout) => false,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
    }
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

    json!({
        "sampledAt": timestamp(),
        "codebergBytes": size,
        "totalBytes": volume.total_space(),
        "availableBytes": volume.available_space(),
    })
}

impl History {
    fn selected_processes(&mut self, system: &System) -> (HashSet<Pid>, &'static str) {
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
                scope = "managed-stack";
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

        (selected, scope)
    }

    pub(super) fn sample(&mut self, system: &System, disk: &Value) {
        let (selected, scope) = self.selected_processes(system);
        let mut processes = Vec::new();
        let mut usage = 0.0;
        let mut memory = 0;

        for process in selected.into_iter().filter_map(|pid| system.process(pid)) {
            usage += process.cpu_usage();
            memory += process.memory();

            processes.push(json!({
                "pid": process.pid().as_u32(),
                "name": process.name().to_string_lossy(),
                "cpuPercent": process.cpu_usage(),
                "memoryBytes": process.memory(),
            }));
        }

        let cores = system.cpus().len().max(1);
        let now = timestamp();
        let point = json!({
            "timestamp": now,
            "scope": scope,
            "disk": disk,
            "processes": [],
            "cpu": {
                "cores": cores,
                "corePercent": usage,
                "usedPercent": usage / cores as f32,
            },
            "memory": {
                "totalBytes": system.total_memory(),
                "usedBytes": memory,
            },
        });

        self.record(now, point, processes);
    }
}
