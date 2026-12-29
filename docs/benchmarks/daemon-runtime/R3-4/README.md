# Local data and generation

Run from the repository root on Linux using the packaged launcher and
release tree. Every replay creates disposable project data. Both web
listeners still start Node. Worker counts refer to separate Rust
`codeberg-d --agent-worker` starts during the observed phases. They
exclude pre-launch migrations and do not count model calls.

## Worker tracing

Parent `07e8c65b`. Require one record per successful child start. Node 24.22.3
did not emit the diagnostics event used by the original trace. Even a
known child produced no trace file. Treat earlier zero counts based on
that channel alone as inconclusive. Other process counters are separate.

```sh
python -m unittest scripts.perf.test_runtime_trace
```

The synthetic preload now observes the child spawn event directly and
records only two allowlisted flags. The test launches stand-ins for both
flags, an unrelated command and another flag, and checks exact output
including omission of a private argument. Both listeners subsequently
recorded two worker starts across two SQLite projects. No latency claim.
Revert the preload, counter and control test together.

## Canvas validators

Parent `2a3277f9`. Two projects can each have a scene named chat-seed at
revision one. The parent incorrectly returned 304 for a different drawing
when given the first project's validator. Include the selected store in
the validator without exposing the local path. Keep polling, edits and
conflict checks with the agent.

```sh
make agent-check
python -m scripts.perf.runtime_canvas "$LAUNCHER" --root "$RELEASE_ROOT"
```

Verify an empty unchanged poll, distinct content for the second project,
a scripted turn with Diagram enabled, a browser edit, a stale write
conflict and independent state after restart. The demo emits text and
does not call a paid model or produce artwork. Timings cover two project
reads plus an unchanged poll, then a complete demo stream. No speed claim.
Revert the validator and fixture together.

All four combinations of JSON and SQLite with direct and proxied
listeners passed. JSON launched no helpers. SQLite launched two during
the first two project views and none during the subsequent scripted
turn in the verification run. Idle worker expiry can vary that count.
