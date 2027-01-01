# Learning service startup breakdown

R3-3a19 · Parent `7ff0ac8d`. Split the previous [setup trace](setup.md)
into consecutive intervals. Retain every step and its order. The fixture
has no saved Knowledge or evaluation examples. The trace captures only
elapsed milliseconds. No model or real repository is used.

| Interval in ms | Proxy median (range) | Private median (range) |
|---|---:|---:|
| Knowledge refresh, including its watcher sync | 80.38 (38.38–106.56) | 51.53 (41.16–76.53) |
| Automatic evaluation refresh | 29.45 (28.41–62.60) | 36.63 (22.45–55.02) |
| Final source watcher sync | 14.10 (7.92–20.19) | 15.32 (7.74–24.40) |
| Directory layout | 10.05 (2.97–39.84) | 8.11 (3.00–20.38) |
| Entire learning service | 162.05 (84.18–210.09) | 131.48 (120.46–151.18) |

[Unchanged control](steps-control.json) · [Five alternating pairs](steps-private.json)

Knowledge refresh, source watching and evaluation scheduling each request
repository versions before checking whether any items need them. Inspect
that empty path next. Preserve cleanup of obsolete watchers, worker wakeups,
evaluation identity and queue recovery. No performance or rollout decision
from the instrumented build.

## Reproduce

Prepare the [setup trial](setup.md#reproduce) on a disposable stack.
Apply the extra [learning patch](learning.patch) before building the agent.
Use a fresh two-project JSON fixture, warm OS cache and zero demo delay.

```sh
here=$PWD
(cd "$TRACE" && git apply "$here/docs/benchmarks/daemon-runtime/R3-3/registry/learning.patch")
npm run typecheck --prefix "$TRACE/agent"
npm run build --prefix "$TRACE/agent"
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$TRACE" --trace-learning --control
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$TRACE" --trace-learning
```

The earlier build failed on the missing learning trace. Focused lint,
type checking and build passed. All 20 launches verified the expected
handler, source and saved reply. Require 13 finite nonnegative intervals
whose sum fits the enclosing time with a 0.1 ms rounding allowance.
Restore the unmodified agent to roll back. No production changes.
