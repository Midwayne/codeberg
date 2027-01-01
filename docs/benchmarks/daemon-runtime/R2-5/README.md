# Project recovery gates

## Terminal JSON snapshots

Parent `d1a3bf8d`. Use the [release application](../R2-3/README.md)
with the demo provider. Each interruption uses a fresh project.

```sh
python -m scripts.perf.runtime_snapshot_recovery "$LAUNCHER" --root "$RELEASE_ROOT"
```

Exit after a completed run checkpoint and immediately before or after
publishing the terminal chat, or just after publishing the corresponding
metadata marker. The control without the new hook missed the exit.
The first case removes the disposable sidecar before restart and
submits a pin as the first request. The second leaves metadata from
before the terminal save. The third supplies the verified marker.

Require the original question, the assistant id from the run, a
completed checkpoint and the correct session pointer. A snapshot already
published must survive without timestamp changes. Toggle the pin on
restart and check the entire record after one further restart. The
final marker must refer to the recovered run. This tests JSON publication
ordering. SQLite transactions have no JSON metadata sidecar.

All six cases passed on the two listeners, as did 14 harness tests.
No timing claim or owner change.

## JSON recovery selection

Parent `e7374900`. Compare the list of linked runs needing recovery
against observed run checkpoint opens. On Linux build the example
under the same target root as the release daemon.

```sh
make check
cargo build --locked --release --all-features --example recovery_compare
python -m scripts.perf.runtime_recovery_compare "$LAUNCHER" --root "$RELEASE_ROOT"
```

The Rust tests first failed without the selection function. A control
that assumed the interrupted record was already verified failed on the
first observed journal read. The comparison reuses the sidebar's file
identity and metadata checks. Ignore a saved marker unless the chat
id, inode, size, nanosecond mtime and linked run agree. An unreadable
record prevents a complete recovery decision even when sidebar listing
could omit it. The example never opens a journal or modifies metadata.

For each listener start from a stale one-turn snapshot. After recovery
check a trusted marker, a different saved run id, an atomic replacement
with identical bytes, a missing marker and a final verified snapshot.
Trace only the disposable checkpoint. Require stable transcript and
timestamps after the initial recovery and byte-identical store contents
across each offline inspection. The comparison assumes an isolated
directory and does not establish concurrent writer exclusion.

All 12 selections matched. Rust formatting, Clippy, 159 Rust tests
and 14 harness tests passed. One macOS CoreML test was skipped.
No timing claim or ownership change.

## SQLite recovery selection

Against `0d7aa331`, check that Rust selects every linked SQLite run
that the existing worker checks, including a missing journal. Use the
JSON commands above. The comparison now exercises both stores. Both
listeners recovered the interrupted record, rechecked the current run
and tried reading the missing checkpoint after its removal in a stopped
fixture. The saved record including timestamps remained identical across
the latter two restarts. All six SQLite and twelve JSON selections matched.

The initial selector test failed to compile without the new entry point.
A read-only SQLite connection then created two files on a WAL-mode
snapshot. The recovery reader now uses immutable mode only on isolated
offline snapshots. Reject existing WAL, shared memory or rollback journal
files since immutable reads could miss transactions. This does not detect
a concurrent writer. Never point this example at a live store. Older
comparison tools still require disposable copies.

Formatting, Clippy, 161 Rust tests and 14 harness tests passed with one
macOS skip. No live dispatch or speed claim. Revert the example and
selector together to return to JSON-only comparison.

## Project recovery gate

Parent `cc51f2aa`. Check recovery through a full round trip to the
pre-migration application used for [admission rollback](../R2-4/README.md#admission-ownership-and-rollback).
Use release builds and disposable stores.

```sh
python -m scripts.perf.runtime_recovery_rollback "$LAUNCHER" --root "$RELEASE_ROOT" \
  --previous "$PREVIOUS_LAUNCHER" "$PREVIOUS_ROOT"
python -m scripts.perf.runtime_admission "$LAUNCHER" --root "$RELEASE_ROOT"
```

Omitting the pin write failed the return check. Four round trips passed
with the edit, including the recovered transcript and unchanged timestamps.
All four concurrent admission replays passed with one journal and one tool
execution. These checks cover the existing owner. The older JSON-only
release still needs [offline export for SQLite](../R2-3/README.md).

Keep project recovery, active admission, subscriptions and session writes
under Node, including the existing SQLite worker. The selectors only
identify candidates in stopped stores. They cannot exclude active writes,
commit a recovered snapshot or maintain subscriber cursors. The
[restart comparison](restarts/README.md) demonstrates no replacement
benefit. Keep R2-3d2, R2-3d3 and R2-4e3c blocked until one owner can
perform those operations under the same gate and pass the timing and
rollback checks. Do not move scheduled dispatch while this is unresolved.

## Offline recovery exclusion

Parent 004c97a3. Require the JSON and SQLite recovery selectors to
decline immediately while a cooperating process holds the same project
directory. A different project must remain readable. Release on success
or error without writing a lock file.

```sh
make check
cargo build --locked --release --all-features --example recovery_compare
python -m scripts.perf.runtime_recovery_compare "$LAUNCHER" --root "$RELEASE_ROOT"
python -m unittest discover -s scripts/perf
```

On Linux the parent returned an empty list in the Rust contention test
and selected the interrupted chat in the independent process test.
The replay takes an exclusive directory lock in Python to simulate
admission on a stopped copy, checks for refusal without output or store
changes, releases it and compares recovery with the existing owner.

The advisory lock only coordinates participants using the same directory
inode. Node does not participate, and replacing the directory can bypass
the gate. Use local disposable fixtures only. No live admission, writer
selection or speed claim. Revert the selector locks and contention checks
together to restore the prior comparison.

All four admission refusals and 18 subsequent recovery selections passed.
Formatting, Clippy, 188 Rust tests and 18 harness tests passed with one
macOS-only Rust skip.

## Settled retry under recovery exclusion

Parent 4f321968. A settled full or compact retry should return exactly
the recorded suffix while retaining the same directory lock from
checkpoint verification through the last journal read. Reject an
occupied project before inspecting its journal. Use the existing
agent serialization and offline release fixtures on Linux.

```sh
make check
cargo build --release --locked --all-features --example retry_compare --example run_compare
python -m scripts.perf.runtime_retry_compare "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_cursor_compare "$LAUNCHER" --root "$RELEASE_ROOT"
python -m unittest discover -s scripts/perf
```

The parent returned a matching retry during simulated recovery and
rejected the cursor argument. The initial combined reader test lacked
an entry point. With a cursor the comparison now returns JSON null for
a fingerprint conflict, an empty array at the end of a matching stream
or the remaining events. A matching request with a missing journal must
fail. A conflict must skip that journal entirely.

The project and run directories remain open throughout the comparison.
Node still owns live subscriptions and admission. Neither a failed read
nor a conflict authorizes new work. Revert the combined reader and
cursor option to restore separate comparisons. No performance claim.

Across both stores and listeners, 20 identity decisions, 24 matching
suffixes and 12 conflicts agreed with the recorded browser outcomes.
All four standalone cursor runs and 18 harness tests passed. Formatting,
Clippy and 190 Rust tests passed with one macOS-only skip.

## Repeated interruption during recovery

Parent 31eb7049. If a recovery process exits after syncing the final
notice but before replacing the running checkpoint, another restart
must retain exactly the same events and save the interrupted status.
The parent produced two consecutive restart errors after the text end.
The real journal test also demonstrated the duplicate after a provider
error. Keep unrelated errors and only suppress an identical trailing
recovery notice after settling open text and tool exchanges.

```sh
npm test --prefix agent -- src/web/runs/
make agent-check
python -m scripts.perf.runtime_run_payload "$LAUNCHER" --root "$RELEASE_ROOT"
python -m unittest discover -s scripts/perf
```

Restore only the interrupted fixture's pending checkpoint after the
first recovery, leaving its synced journal in place. All four Linux
store and listener combinations preserved the exact journal bytes,
tool result and stream offsets, completed the checkpoint and reopened
on the Node listener. The focused suite passed 86 tests with one skip.
This guards future appends. It leaves existing duplicate entries intact
to preserve cursors. Revert the trailing event check to restore
unconditional publication. No journal format or performance change.

The agent and UI check passed with 2308 tests, 23 skips, 12 lint tests
and the existing Vite chunk warning. This includes guide rendering before
setup. All 18 harness tests passed.

## Journal closure after a failed checkpoint

Parent a217472c. Require immediate file release when recovery appends
a restart notice but cannot publish the replacement checkpoint. Use a
directory at the intended file destination in a fresh fixture to force
a real rename failure. Track opened handles through the journal test
instrumentation and check them before teardown.

```sh
npm test --prefix agent -- src/web/runs/journal-handles.test.ts src/web/runs/recovery.test.ts
make agent-check
python -m unittest discover -s scripts/perf
```

The parent left an open handle after the rejection. Closing in a
finally block released it while retaining the durable event and
propagating the rename error. The three focused checks passed in an
isolated source copy. The change affects the Node recovery path only.
No format or performance change. Reverting to close only on success
restores the leak on failed writes.

The parent also failed in the checkout. All 2309 agent and UI tests,
12 lint tests and 18 harness tests passed with 23 skips and the existing
Vite chunk warning.

## Reconnect during admission

Parent d934ddf8. A status or stream lookup by request ID must never
expose a run discarded during its initial writes. Preserve the same
stream and run ID on success. Keep a different chat readable during
the wait. No writer or performance change.

```sh
make agent-check
python -m scripts.perf.runtime_admission_read "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_admission "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_retry_compare "$LAUNCHER" --root "$RELEASE_ROOT"
python -m unittest discover -s scripts/perf
```

The parent returned the discarded object during a failed chat save
and HTTP 200 for a pending journal that failed publication. The
initial test used a promise helper outside the TypeScript target.
The revised test uses a standard promise.

In a fresh Linux fixture hold the first journal rename until both
requests reach Node. Fail that rename and require 404 for status,
204 with no events for the stream and a complete retry. Separately
release it successfully and compare run IDs and every event. Both
paths passed on both listeners and both stores, including the Rust
proxy. All four duplicate-admission and four settled-retry comparisons
passed. A waiting reader now depends on the original writes finishing.
Revert the admission helper and lookup changes to restore early access.

Agent and UI checks passed with 2310 tests, 23 skips, 12 lint tests and
the existing Vite chunk warning. All 18 harness tests passed.

## Stop during admission

Parent c4cc336a. Stop arriving while the initial journal or chat snapshot is
being saved must never invoke the chat generator. Once initial saves succeed,
the run records `status: "stopped"` and its `{ type: "abort", reason: "Stopped by user" }`
chunk, and replays that abort to the original stream, reconnects, retries and
after restart. If initial saves fail after a Stop by request ID, status returns
404 and later retries of that request ID are rejected with 409.

```sh
make agent-check
python -m scripts.perf.runtime_admission_stop "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_admission_read "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_admission "$LAUNCHER" --root "$RELEASE_ROOT"
python -m unittest discover -s scripts/perf
```

The parent invoked `generate` once in all three pending-save Stop cases and in
the pre-generation journal history load case, even with an already-aborted
signal. `RunStops` now tracks in-flight stops across pre-admission and initial
publication, aborts matching pending runs immediately, and applies recorded
stops before execution begins; `executeRun` checks `signal.throwIfAborted()`
before loading history and before calling `generate`.

In fresh Linux fixtures holding the first `run.json` rename until Stop reaches
Node, both failed-save and succeeded-save cases passed across JSON and SQLite
stores and both Node and Rust listeners (8 cases total), including restart
verification and `x-codeberg-status: stopped` stream headers. All 8 reconnect
cases and 4 duplicate-admission replays also passed. No writer or performance
change. Revert the `RunStops`, `SearchRuns` and `executeRun` stop guards to
restore the prior behavior.

Agent and UI lint, typecheck, build and 12 lint tests passed (with the existing
Vite chunk warning). In the full vitest run, 2314 tests passed with 23 skips
and one unrelated timeout in `src/core/script/tool.test.ts` (`streams printed
output to a context file when asked`, 5000 ms limit under parallel load), which
passed 17/17 on focused retry (2315 passed total). All 18 harness tests passed.

## Offline Rust journal recovery

Parent 55dd76f. Recover an interrupted `"running"` journal offline in Rust under
the project directory lock: quarantine torn trailing lines (including split
UTF-8), verify external `.outputs/` payload digests within the 32 MiB budget,
close open tool calls (with streaming subagent salvage) and text/reasoning
streams in insertion order, suppress duplicate trailing restart notices, sync
and close `events.jsonl` before atomically replacing `run.json`, and leave
already-settled journals untouched.

```sh
cargo fmt --all --check
cargo clippy --locked --release --all-targets --all-features -- -D warnings
cargo test --locked --release --all-features --test run_recovery
cargo build --locked --release --all-features --example journal_recover_compare
python -m scripts.perf.runtime_journal_recover "$LAUNCHER" --root "$RELEASE_ROOT"
```

All 5 Rust integration tests passed with zero Clippy warnings, and all 4
Node-vs-Rust parity cases (JSON and SQLite stores across Node and Rust
listeners) produced identical recovered chunks, identical `events.jsonl`
entries, and idempotent repeat recovery. Node retains live run ownership until
session/run writers and execution dispatch move together.
