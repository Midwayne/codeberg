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
