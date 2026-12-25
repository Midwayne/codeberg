use super::labels;
use super::{timestamp, History, DISK_INTERVAL, SAMPLE_INTERVAL};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;
use sysinfo::{Disks, Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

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

        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_exe(UpdateKind::OnlyIfNotSet);
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        crate::sync::lock(&history).sample(&system, &volume);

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
    /// The launcher (or the daemon's parent) is the managed stack's root.
    fn root(system: &System, daemon: Pid) -> Option<Pid> {
        let configured = std::env::var("CODEBERG_RESOURCE_ROOT_PID")
            .ok()
            .and_then(|pid| pid.trim().parse::<u32>().ok())
            .map(Pid::from_u32);

        configured.or_else(|| system.process(daemon)?.parent())
    }

    fn selected_processes(
        &mut self,
        system: &System,
    ) -> (HashSet<Pid>, HashSet<Pid>, &'static str) {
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

        let web: HashSet<_> = self.clients.keys().copied().collect();
        let mut scope = if web.is_empty() {
            "daemon-process-tree"
        } else {
            "web-and-daemon"
        };

        let root = Self::root(system, daemon).and_then(|pid| system.process(pid));
        if let Some(root) = root.filter(|p| p.name() == "codeberg") {
            selected.insert(root.pid());
            scope = "managed-stack";
        }

        (descendants(system, selected), web, scope)
    }

    pub(super) fn sample(&mut self, system: &System, disk: &Value) {
        let (selected, web, scope) = self.selected_processes(system);
        let previous = std::mem::take(&mut self.seen);
        let mut complete = !previous.is_empty();
        let mut processes = Vec::new();
        let mut usage = 0.0;
        let mut memory = 0;

        for process in selected.into_iter().filter_map(|pid| system.process(pid)) {
            let identity = (process.pid(), process.start_time());
            self.seen.insert(identity);
            memory += process.memory();

            // CPU needs two samples of the same process; report none until then.
            let cpu = previous.contains(&identity).then(|| process.cpu_usage());
            usage += cpu.unwrap_or_default();
            complete &= cpu.is_some();

            processes.push(json!({
                "pid": process.pid().as_u32(),
                "name": labels::label(process, web.contains(&process.pid())),
                "cpuPercent": cpu,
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
                "corePercent": complete.then_some(usage),
                "usedPercent": complete.then_some(usage / cores as f32),
            },
            "memory": {
                "totalBytes": system.total_memory(),
                "usedBytes": memory,
            },
        });

        self.record(now, point, processes);
    }
}

/// The roots and their descendants, minus browsers and whatever they start.
fn descendants(system: &System, mut selected: HashSet<Pid>) -> HashSet<Pid> {
    let mut blocked: HashSet<Pid> = system
        .processes()
        .values()
        .filter(|p| labels::excluded(p))
        .map(|p| p.pid())
        .collect();

    loop {
        let count = selected.len() + blocked.len();

        for p in system.processes().values() {
            let Some(parent) = p.parent() else { continue };

            if blocked.contains(&parent) {
                blocked.insert(p.pid());
            } else if selected.contains(&parent) && !blocked.contains(&p.pid()) {
                selected.insert(p.pid());
            }
        }

        if selected.len() + blocked.len() == count {
            break;
        }
    }

    selected.retain(|pid| !blocked.contains(pid));
    selected
}
