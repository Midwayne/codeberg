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
