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
