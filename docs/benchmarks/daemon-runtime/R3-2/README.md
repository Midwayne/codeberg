# Queue discovery and scheduling

## Startup discovery

Parent `c7f1bf52`. Capture startup before making any browser request.
The launcher writes its usual browser handoff into the synthetic home.
The preload holds the completion of asynchronous filesystem checks, then
records operation names and synthetic IDs. A read of a project's background
job directory during initialization indicates handler restoration.

```sh
python -m scripts.perf.runtime_queues "$LAUNCHER" --root "$RELEASE_ROOT"
```

Both listeners held 128 lookups for 64 projects. Releasing them allowed
all 100 projects to finish both checks. An invalid schedules directory
reported ENOTDIR in the second project. Schedule-only, background-only
and combined queues in the final three projects each initialized once.
A control without the instrumentation timed out waiting for probes.
All 14 harness tests passed.

The trace writes synchronously. Never use this setup for timing.
No jobs or application owners changed. Revert the two replay files and
tracker independently. R2 admission still gates any transfer of dispatch.

## Offline queue discovery

Parent `f93e8892`. Compare a serial, read-only Rust scan with the
handler trace above. Reuse validated catalog IDs and descriptor-relative
opens. Missing paths are normal. Report a project with an unreadable
or linked path separately and continue scanning. The agent's access
checks can follow links, so this stricter comparison cannot replace them
without resolving the policy for live stores.

```sh
make check
cargo build --locked --release --all-features --example queue_compare
python -m scripts.perf.runtime_queue_compare "$LAUNCHER" --root "$RELEASE_ROOT"
```

The first Rust test failed without the discovery entry point. Formatting,
Clippy, 167 Rust tests and 14 harness tests passed with one macOS skip.
Both 100-project listener traces agreed with Rust on the three selected
projects and the invalid directory. A separate 10,000-project scan also
matched, with unchanged file contents. No handler starts in the reader.
No speed claim. Revert the reader and comparison together.
