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

## Canvas worker deferral

Parent `478973d4`. The proposal was to skip session initialization on canvas GETs.
The selected handler would still hold the project request guard, delegate
to the same canvas reader and leave all writes on their existing path.
The parent failed a zero-worker assertion for SQLite. A disposable TypeScript
candidate avoided two launches but deferred one to the next demo turn.

```sh
for trial in 1 2 3 4 5; do
  python -m scripts.perf.runtime_canvas "$LAUNCHER" --root "$RELEASE_ROOT" --sqlite-only
done
```

Use the same harness on each build. The candidate patch is intentionally
excluded. To repeat the experiment, route canvas GETs inside the guarded
project dispatch before building the session handler. Construct the
canvas store from the selected project environment. Leave POST and PUT
on the full handler. See [observations](canvas.tsv) for raw samples.

| Listener | Median view ms, parent → candidate | Median demo turn ms, parent → candidate |
| --- | --- | --- |
| Node | 414.7 → 33.1 | 359.1 → 389.5 |
| Rust proxy | 363.3 → 35.1 | 270.3 → 461.9 |

These exploratory series ran in blocks on a shared Linux host during
other tests. The baseline used the same canvas fix before the independent
Tools cancellation edit. One candidate restart exited before browser
handoff. A diagnostic retry and all ten measured candidate runs completed.
The times are noisy, lack a first-token breakdown and do not establish a
rollout benefit. Retain the existing route and remeasure with interleaved
trials, matched load and first-token instrumentation before reconsidering.
Reverting this report changes no behavior.

## Verify saved themes without generation

Parent `51731a30`. Use Chromium without a configured chat model. Check the default
theme, save a synthetic custom theme in browser storage, reload and
observe the applied theme. An intentionally different saved selection
failed to apply the expected theme.

```sh
python -m scripts.perf.runtime_themes "$LAUNCHER" --root "$RELEASE_ROOT"
```

Neither listener issued a generation request on reload. Both rejected
a cross-origin generation request with 403. Explicit generation without
a model returned 502 and left the saved theme intact. Neither phase
started a Rust worker. This covers unavailable generation only. Successful
model execution stays with the agent. No speed claim. Revert the replay.

## Preserve saved knowledge after a failed study

Parent `4e7daaaf`. Recover saved codebase findings after a failed study. A
negative control selecting the first project twice failed isolation.

```sh
python -m scripts.perf.runtime_knowledge "$LAUNCHER" --root "$RELEASE_ROOT"
```

Both listeners preserved the last notes and sources, redacted the marker
in the error and returned idle for the other project. Disabled study
returned 409 and left the file byte-identical. Neither view nor rejection
started a Rust worker. No model call or training export. Keep generation
with the agent. No latency claim. Revert the replay.

## Verify learning review and evaluation exports

Parent `84bbf047`. Check disabled capture and reviewed examples separately from
saved knowledge. Synthetic controls failed on a missing candidate,
missing approved export and missing evaluation detail.

```sh
python -m scripts.perf.runtime_learning "$LAUNCHER" --root "$RELEASE_ROOT"
```

Both listeners excluded stale examples, ignored incomplete JSON,
isolated project queues and returned only the eligible evaluation row.
List and detail marked a saved report as self-graded. At 63 rows the
review started no worker. At 64 rows it started one Rust helper. The
demo turn completed without persisting training events. Launches during
concurrent builds sometimes exited before browser handoff. Retained-log
reruns with the built stack passed on both listeners. The exact cause
remains unknown. No live evaluation or latency claim. Revert the replay.
