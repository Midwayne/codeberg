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

## Time changes without browser traffic

Parent `843ab002`. Use the release stack with a demo agent. Never change
the system clock. The preload offsets only the disposable Node process's
`Date.now()`. The scheduler ticks on real timers. This simulates missed
wall-clock intervals rather than suspending the host.

```sh
python -m scripts.perf.runtime_schedule_clock "$LAUNCHER" --root "$RELEASE_ROOT"
```

A control without clock offsets timed out waiting for the first future
occurrence. Start with an overdue job for a deleted chat and a future
hourly job. Require cancellation without a journal. Jump ahead by three
and a half hours, require a single completed occurrence and check the
next deadline stays on its original cadence. Move the clock back, wait
for two queue reads and verify the journal is unchanged. Finally advance
past the next deadline and require exactly two completed request IDs.

The fixture uses synchronous clock reads and a single trial per case.
Delay measures first journal creation relative to the simulated wake.
No speed claim or ownership change.

All four cases and 14 harness tests passed. First admission took 994 ms
direct and 1,011 ms via the proxy for JSON, 980 ms direct and 982 ms via
the proxy for SQLite. No occurrence was duplicated. Revert the replay
and preload together.

## Scheduled dispatch interruption

Parent `0952a41b`. Use both listeners and both stores. Stop the disposable
agent immediately after an actual atomic rename publishes the reservation,
the running journal or the completed journal. Restart without opening the
browser. Check that a reservation alone admits one run, a running journal
becomes interrupted and fails the job, and a completed journal settles the
job. Require a single journal, the original run identity when present and
a matching queue reference.

```sh
python -m scripts.perf.runtime_schedule_exit "$LAUNCHER" --root "$RELEASE_ROOT"
```

The missing-exit control timed out. This tests process interruption,
not power loss. The launcher, scheduler and journal formats are unchanged.

All 12 interruption cases and 14 harness tests passed. This establishes
restart behavior for a single active owner. Revert the preload and replay
independently of production code.

## Competing launchers

Parent `452f3bc7`. Hold the first demo agent after publishing a running
reservation. Start a second launcher on different ports with the same
synthetic home. Release the hold when the second launcher refuses or the
second agent reaches the same boundary. Count actual demo grep calls.
A single journal is insufficient evidence because both owners derive the
same filename from the request.

```sh
make launcher-check
(cd launcher && go build -o "$LAUNCHER" ./cmd/codeberg)
python -m scripts.perf.runtime_schedule_race "$LAUNCHER" --root "$RELEASE_ROOT"
```

The parent completed one journal but ran grep twice and recorded four
usage calls in a JSON fixture. The new launcher holds a nonblocking flock
on the home directory before writing starter files or starting services.
It closes the descriptor on return or exec. A competing launcher exits
before opening a second queue. A different directory can be used
independently. No stale lock file cleanup is needed.

All four Linux combinations refused the competitor, ran grep once and
reopened the same completed occurrence. Launcher size checks, vet and
tests including alias exclusion, release and independent homes passed.
All 14 harness tests passed. The UI built with existing chunk warnings.
Chromium opened the updated storage guide before project or model setup.

This is cooperative launcher exclusion. Older versions, manually started
components and orphaned children can bypass it. Directory flock support
is required. macOS behavior remains unmeasured. Do not transfer admission
or dispatch based on this test alone. Revert the launcher change to restore
prior startup and keep one owner manually. No persistent format change.

## Background job recovery

Parent `94a2e9ca`. Seed running, cancelling, completed, failed, cancelled
and interrupted tools, with an identical chat and job ID in another
project. Wait for both unfinished records to become interrupted before
making the first request. A control expecting the original states failed.

```sh
python -m scripts.perf.runtime_background_recovery "$LAUNCHER" --root "$RELEASE_ROOT"
```

All four listener and storage combinations passed. The public summaries
reported uncertain jobs as failed, omitted private fields and rejected
further stopping. No demo grep ran. Existing terminal bytes were unchanged,
restart preserved the recovered summaries, and deleting the chat left
only the other project's job. The 14 harness tests passed. No ownership
or performance change. Revert the synthetic replay independently.

## Queue ownership gate

Parent `7ebb1a39`. Run the scheduled exit matrix with the updated launcher,
then use the earlier application from the
[admission rollback](../R2-4/README.md#admission-ownership-and-rollback)
to reopen the interrupted queue. Only one stack runs at a time.

```sh
python -m scripts.perf.runtime_schedule_exit "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_schedule_exit "$LAUNCHER" --root "$RELEASE_ROOT" \
  --previous "$PREVIOUS_LAUNCHER" "$PREVIOUS_ROOT"
```

The previous reader supports both stores. The tagged JSON-only release
still requires offline export for SQLite. The launcher lock cannot exclude
older or direct writers, and selecting offline queues cannot reserve an
occurrence under the project deletion gate. Active admission, subscriptions,
recovery and job dispatch must stay together under Node. Keep the Rust
comparison offline. Revert only the rollback option to remove this check.

Both current and previous stacks passed all 12 cases each, with one
journal per reservation and stable identity after admission. All 14
harness tests passed. No timing claim or dispatch change.
