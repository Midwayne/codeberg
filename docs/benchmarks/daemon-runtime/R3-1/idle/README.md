# Resource ownership gate

Application `2743d1f8`, harness parent `6b36eaa6`. Check that the opt-in
listener can preserve one application process tree across visibility
changes and still admit a due job exactly once while requests overlap.
Use the same synthetic fixture and three ten-minute phases as the
[original baseline](../../R0-2c/full/README.md). The earlier runtime,
machine load and feature sets differ. This is an observational check,
unsuitable for a speed claim or default change.

Use the [release setup](../../R0-2a/unchanged/README.md), all daemon
features, vectors off at launch, and the built UI with the demo agent.
Linux 6.18.64, AMD EPYC 9V74, two CPU quota, 8 GiB memory limit,
Rust 1.101.0, Go 1.27.4, Node 24.22.3. Fresh synthetic homes with one
saved chat for the idle phases and three for the busy phase. Browser
profile shared between phases, OS caches uncontrolled. No concurrent
builds or application test suites during the full run.

```sh
cat > "$PROXY" <<'SH'
#!/bin/sh
export CODEBERG_WEB_RUNTIME=rust
exec "$LAUNCHER" "$@"
SH
chmod +x "$PROXY"
export LAUNCHER
python -m scripts.perf.runtime_idle "$PROXY" --root "$RELEASE_ROOT" \
  --seconds 2 --interval 1 --out "$RESULTS/smoke"
python -m scripts.perf.runtime_idle "$PROXY" --root "$RELEASE_ROOT" --out "$RESULTS/full"
python -m scripts.perf.runtime_idle "$LAUNCHER" --root "$RELEASE_ROOT" --out "$RESULTS/direct"
```

[Raw samples](samples.jsonl) and [per-process totals](summary.json)
separate Chromium from the launcher, daemon and Node. RSS includes shared
pages more than once. Voluntary context switches approximate wakeups on
this kernel. The sampler sees processes, not individual JS workers.

| Phase | App CPU s | Voluntary switches | Peak RSS MiB | Final RSS MiB | Browser CPU s |
|---|---:|---:|---:|---:|---:|
| Visible R0 | 1.82 | 5,744 | 112.7 | 106.9 | 5.45 |
| Visible Rust | 6.57 | 6,565 | 118.1 | 103.3 | 9.27 |
| Visible Direct | 5.80 | 5,753 | 117.1 | 104.5 | 6.61 |
| Hidden R0 | 1.23 | 2,982 | 107.4 | 99.9 | 0.95 |
| Hidden Rust | 4.19 | 2,955 | 103.3 | 99.1 | 0.70 |
| Hidden Direct | 4.26 | 3,039 | 104.6 | 100.7 | 0.75 |
| Closed R0 | 1.47 | 3,037 | 100.0 | 98.5 | 0.82 |
| Closed Rust | 3.85 | 3,011 | 99.4 | 99.4 | 0.59 |
| Closed Direct | 4.08 | 3,038 | 100.7 | 100.5 | 0.61 |
| Busy R0 | 0.46 | 4,410 | 135.7 | 135.7 | 0.01 |
| Busy Rust | 0.90 | 3,861 | 131.8 | 120.6 | 0.01 |
| Busy Direct | 1.03 | 3,822 | 137.8 | 137.8 | 0.00 |

Through Rust the two interactive runs overlapped for 5,611 ms. The scheduled journal appeared 4,856 ms late.
With the [direct listener](direct/summary.json), overlap was 5,737 ms and
the journal appeared 4,817 ms late. Each job completed exactly once.
All 381 Rust and 380 [direct samples](direct/samples.jsonl) contained one
launcher, daemon and Node process. Recomputing the per-process summaries
from the samples reproduced every aggregate.

App CPU increased versus R0 in both arms. The daemon used 4.20 CPU seconds
in the visible Rust phase and 3.84 direct versus 0.39 in R0. During the
control the host listed about 2,500 defunct processes. System-wide process
scans could be sensitive to that count. This was a single sequential
comparison with Rust first. It cannot attribute the change to a specific
component. A clean-host repeat with alternating pairs is needed before
claiming a benefit.

Keep the daemon sampler and agent fallback. Keep live accounting in Node.
The [append replay](../README.md#shared-appends-and-cleanup) demonstrates
that the read path needs pending writes and process-local failure counts.
The comparison has no shared write barrier or production collation binding.
Leave the default listener and job admission unchanged. Only the measurement
files and tracker need reverting.
