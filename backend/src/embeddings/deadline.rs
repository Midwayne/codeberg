use std::{io, process::Child, sync::mpsc, time::Duration};

/// Own the child independently of its pipes. Killing a stalled worker releases
/// both a blocked write and a blocked read without waiting on the model lock.
pub(super) struct Deadline(mpsc::Sender<bool>);

impl Deadline {
    pub(super) fn start(child: Child, timeout: Duration) -> io::Result<Self> {
        let guard = Guard(child);
        let (tx, rx) = mpsc::channel();

        std::thread::Builder::new()
            .name("embedding-deadline".into())
            .spawn(move || {
                // Startup is bounded too, including the READY handshake.
                let mut active = true;
                loop {
                    let event = if active {
                        rx.recv_timeout(timeout).ok()
                    } else {
                        rx.recv().ok()
                    };

                    match event {
                        Some(state) => active = state,
                        None => break,
                    }
                }

                drop(guard);
            })?;

        Ok(Self(tx))
    }

    pub(super) fn active(&self, state: bool) -> io::Result<()> {
        self.0
            .send(state)
            .map_err(|_| io::ErrorKind::TimedOut.into())
    }
}

// Keep process group IDs registered only while their leaders are unreaped.
// A worker may own a model server, including while blocked during startup.
#[cfg(unix)]
mod groups {
    use rustix::process::{kill_process_group, Pid, Signal};
    use std::sync::Mutex;
    use std::{io, process::Child};

    static ACTIVE: Mutex<Option<Vec<Pid>>> = Mutex::new(Some(Vec::new()));

    pub(super) fn spawn(command: &mut std::process::Command) -> io::Result<Child> {
        use std::os::unix::process::CommandExt;

        let mut active = crate::sync::lock(&ACTIVE);
        let groups = active.as_mut().ok_or(io::ErrorKind::Interrupted)?;

        let child = command.process_group(0).spawn()?;
        groups.push(Pid::from_child(&child));

        Ok(child)
    }

    pub(super) fn stop(child: &Child) {
        let mut active = crate::sync::lock(&ACTIVE);
        let pid = Pid::from_child(child);

        if let Some(groups) = active.as_mut() {
            groups.retain(|&id| id != pid);
            let _ = kill_process_group(pid, Signal::KILL);
        }
    }

    pub(crate) fn shutdown() {
        if let Some(groups) = crate::sync::lock(&ACTIVE).take() {
            for pid in groups {
                let _ = kill_process_group(pid, Signal::KILL);
            }
        }
    }
}

pub(crate) fn shutdown_workers() {
    #[cfg(unix)]
    groups::shutdown();
}

pub(super) fn spawn(command: &mut std::process::Command) -> io::Result<Child> {
    #[cfg(unix)]
    return groups::spawn(command);

    #[cfg(not(unix))]
    command.spawn()
}

// The guard also cleans up if the watchdog thread cannot be started.
struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        #[cfg(unix)]
        groups::stop(&self.0);

        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
