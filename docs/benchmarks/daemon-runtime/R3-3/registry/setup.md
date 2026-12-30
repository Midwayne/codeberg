# First-use project setup

R3-3a18 · Parent `9b990820`. Locate work that moves between the
citation and the first answer. The [instrumentation](setup.patch)
records elapsed milliseconds in the disposable agent. It keeps project
construction, resource startup, run recovery and learning startup in
their original order. The final local trace write is outside these
intervals but inside the end-to-end timings.

## Results

The ordinary route completed project setup during the source request.
The private route performed setup on the first chat. All 20 launches
recorded exactly one initialization, returned the expected source and
saved the streamed answer.

| Phase in ms | Proxy median (range) | Private median (range) |
|---|---:|---:|
| Construction through resource start | 4.18 (3.58–4.35) | 4.68 (4.37–4.97) |
| Run recovery | 23.59 (12.64–28.55) | 21.51 (13.35–36.49) |
| Learning service initialization | 104.03 (90.07–131.36) | 117.12 (98.83–163.01) |

Learning service initialization occupied the longest measured interval.
It includes Knowledge and Learning startup tasks. These numbers do not
identify which task dominates. Trace the individual steps next.

The paired submit-to-text increase was 119.23 ms, within the 139.76 ms
control maximum on this run. The control also had one 550.40 ms learning
startup. Preserve that sample. This diagnostic run does not supersede
the [unmodified first-answer regression](first.md) or justify enabling
the launcher flag.

[Control data](phase-control.json) · [Private reader data](phase-private.json)

## Reproduce

Use the [same first-use environment](first.md#reproduce) and a separate
checkout with the ordinary release daemon. Apply only the setup patch
to the agent. Never use a live home. Remove the instrumented build to
roll back. No shipped code or storage change.

```sh
here=$PWD
(cd "$TRACE" && git apply "$here/docs/benchmarks/daemon-runtime/R3-3/registry/setup.patch")
npm run typecheck --prefix "$TRACE/agent"
npm run build --prefix "$TRACE/agent"
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$TRACE" --trace --control
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$TRACE" --trace
```

The unchanged agent failed the trace check. Focused lint, type checking,
build, Python formatting and the paired replays passed. No speed claim.
