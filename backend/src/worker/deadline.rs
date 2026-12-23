use std::{io, process::Child, sync::mpsc, time::Duration};

/// Own the child independently of its pipes. Killing a stalled worker releases
/// both a blocked write and a blocked read without waiting on the model lock.
pub(super) struct Deadline(mpsc::Sender<bool>);

impl Deadline {
    pub(super) fn start(mut child: Child, timeout: Duration) -> io::Result<Self> {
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
                let _ = child.kill();
                let _ = child.wait();
            })?;
        Ok(Self(tx))
    }

    pub(super) fn active(&self, state: bool) -> io::Result<()> {
        self.0
            .send(state)
            .map_err(|_| io::ErrorKind::TimedOut.into())
    }
}
