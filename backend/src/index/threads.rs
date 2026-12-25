//! Threads for indexing. The first index of a project uses every core; later
//! refreshes run on a smaller pool at a lower priority, so searches and the
//! rest of the machine stay responsive while a large change is re-indexed.

use rayon::{ThreadPool, ThreadPoolBuilder};
use std::sync::OnceLock;

/// Run `work` on the pool for this refresh. Parallel iterators inside it use
/// that pool's threads.
pub(super) fn run<T: Send>(first: bool, work: impl FnOnce() -> T + Send) -> T {
    match background().filter(|_| !first) {
        Some(pool) => pool.install(work),
        None => work(),
    }
}

/// Half the cores at background priority. `None` if the pool cannot start,
/// in which case work runs on the shared pool.
fn background() -> Option<&'static ThreadPool> {
    static POOL: OnceLock<Option<ThreadPool>> = OnceLock::new();

    POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(2, usize::from);

        ThreadPoolBuilder::new()
            .num_threads((cores / 2).max(1))
            .thread_name(|n| format!("codeberg-index-{n}"))
            .start_handler(|_| lower_priority())
            .build()
            .ok()
    })
    .as_ref()
}

#[cfg(target_os = "macos")]
fn lower_priority() {
    // SAFETY: Sets only the calling thread's own quality-of-service class.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn lower_priority() {
    // On Linux a thread ID names one thread, so this renices only this one.
    let _ = rustix::process::setpriority_process(Some(rustix::thread::gettid()), 10);
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
fn lower_priority() {}
