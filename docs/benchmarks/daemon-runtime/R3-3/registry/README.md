# Warm citation reads

R3-3a9 · Parent `a0bde193`. A uses the Rust web listener and the current
Node source handler. B adds the [disposable patch](registry.patch) to the
same parent. Only synthetic reads expected to succeed carry the trial header.
The patch is a measurement instrument. Never install the
patched binary or run it on real data.

## Decision

Compare 55 successful warm reads per release launch. Require exact JSON
equality, owner markers, stable child sets, and a paired median reduction
above the maximum absolute unchanged-build paired delta and 10% of the
parent median. This is an isolated feasibility test. Keep production routing
unchanged regardless of the result. No regression allowance for first
answer, idle resources, search or job delay without their separate gates.

| Five pairs, milliseconds per batch | A median (range) | B median (range) | Median paired B − A |
|---|---:|---:|---:|
| [Same binary twice](release-control.json) | 176.38 (165.48–396.39) | 193.58 (168.94–217.36) | +0.11 |
| [Proxy and registry](release-comparison.json) | 177.21 (171.10–182.45) | 28.87 (23.56–30.38) | −150.46 |

**The short batch failed the noise gate.** Two slow control batches
raised the maximum absolute unchanged difference to 223.03 ms. Keep both
samples. No speed claim or route change. Test longer batches against a
simpler handler in TypeScript next.

Every measured batch returned 336,125 body bytes.
The timer includes Python requests, local HTTP, any internal
tool calls, JSON decoding and equality checks. The direct reader avoids
tool round trips after warmup. Both stacks still launch
Node. This experiment does not measure initial page load, first answer,
concurrent indexing, error responses, browser rendering or idle cost.

| Process | Median CPU ms A / B | Median final RSS MiB A / B |
|---|---:|---:|
| Launcher | 0 / 0 | 9.90 / 9.91 |
| Daemon | 40 / 10 | 16.75 / 16.08 |
| Node (MainThread) | 160 / 0 | 107.76 / 81.40 |

The browser opener stub also appeared with zero CPU and RSS. Samples are
process snapshots before and after the batch. CPU resolution is 10 ms.
Final RSS can include shared pages and the batches have different lengths.
Do not infer steady-state savings from these figures.

## Reproduce

Linux 6.18.64 x86_64, AMD EPYC 9V74, two CPU quota, 8 GiB memory,
Rust 1.101.0, Node 24.22.3, Go 1.27.4. Use the release launcher and
built agent from the [launch replay](../../R0-2a/unchanged/README.md).
Use two disposable checkouts of the parent with those same agent assets
and separate target directories. Run the harness from this revision.

```sh
here=$PWD
(cd "$A" && cargo build --locked --release --all-features --target-dir target --bin codeberg-d)
python -m scripts.perf.runtime_citation_bench "$LAUNCHER" --a "$A" --control
(
  cd "$B"
  git apply "$here/docs/benchmarks/daemon-runtime/R3-3/registry/registry.patch"
  cargo build --locked --release --all-features --target-dir target --bin codeberg-d
)
python -m scripts.perf.runtime_citation_bench "$LAUNCHER" --a "$A" --b "$B"
```

Alternate AB and BA on fresh JSON homes without vectors. The deterministic
fixture has two projects, nested roots, duplicate paths, symlinks and
truncated files. Warm all 11 successful cases once, then repeat five times
without clearing filesystem caches. Require the direct marker on every B
response in the comparison and reject it on all proxy responses.

The initial all-proxy comparison failed the marker check as intended.
The first staged checkout lacked launcher markers and failed before
handoff. Adding the backend and scripts directories fixed the fixture.
A shared Cargo target reused the patched binary on a subsequent build,
which a byte comparison caught. Keep targets separate during reproduction.

The initial [control](control.json) and [comparison](comparison.json)
used a parent binary from the release test build. Its bytes differed from
a fresh release build, so the table uses the complete repeat with matching
build commands. The rebuilt parent had no probe marker. Both packaged
citation replays and another 55-read proxy sample passed after rollback,
along with 15 harness tests. No production source change. Before considering routing, check
project admission, timeouts, root changes, special files and errors.
