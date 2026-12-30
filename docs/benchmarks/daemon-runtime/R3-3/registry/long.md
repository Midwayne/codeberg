# Longer citation batches

R3-3a10 · Parent `8381de89`. Repeat the [short measurement](README.md)
with a TypeScript variant that handles source requests immediately after
project selection, deletion checks and active request tracking. It reuses
the existing source route without starting a project runtime. The Rust
probe is unchanged. Both builds use the Rust browser listener and still
launch Node. Only disposable copies receive the patches.

## Criterion

50 rounds of 11 reads. Compare the existing Rust probe with the simpler
TypeScript handler served by the same Rust proxy after an 11-read warmup.
Use five alternating pairs. Require the median paired reduction to exceed
both 10% of the simpler baseline and the maximum absolute difference in
five identical TypeScript pairs. Fail any body, marker or process mismatch.
Do not change routing. First-answer, search, idle and scheduler gates stay closed.

## Reproduce

Use the same release environment as the short run. Prepare A and B as
described there, including the registry patch on B. Apply the
[TypeScript patch](simple.patch) only to the disposable A checkout.

```sh
here=$PWD
(
  cd "$A"
  git apply "$here/docs/benchmarks/daemon-runtime/R3-3/registry/simple.patch"
  npm run typecheck --prefix agent
  npm run build --prefix agent
)
python -m scripts.perf.runtime_citation_bench "$LAUNCHER" --a "$A" --simple --rounds 50 --control
python -m scripts.perf.runtime_citation_bench "$LAUNCHER" --a "$A" --simple --rounds 50 --b "$B"
```

The original harness rejected the new flags. The unmodified agent then
failed the TypeScript marker check as intended. The trial handler passed
focused lint, type checking and the agent build. Revert by using the
ordinary release stack with neither patch. The patches never ship.

## Results

| Five pairs, milliseconds per batch | A median (range) | B median (range) | Median paired B − A |
|---|---:|---:|---:|
| [TypeScript twice](long-control.json) | 2085.33 (1534.76–2161.70) | 1581.91 (1452.99–1882.43) | −202.90 |
| [TypeScript and Rust](long-comparison.json) | 1552.07 (1455.51–1589.79) | 265.85 (228.92–355.43) | −1234.36 |

**The longer workload cleared the timing threshold.** The paired median
reduction exceeded the maximum absolute control difference of 594.56 ms
and the 155.21 ms relative threshold. All 11,000 timed responses matched
their expected JSON and handler. Every batch returned 3,361,250 body bytes.

| Process | Median CPU ms A / B | Median final RSS MiB A / B |
|---|---:|---:|
| Launcher | 0 / 0 | 9.89 / 9.90 |
| Daemon | 420 / 140 | 18.51 / 17.76 |
| Node (MainThread) | 1260 / 0 | 172.02 / 81.67 |

The opener stub used zero measured CPU and RSS. As in the short run,
the process list stayed stable between snapshots. A zero CPU reading
can mean less than one 10 ms tick. Batch lengths differ and RSS counts
shared pages. The snapshots do not measure retained memory after idle.

This supports further parity work for repeated successful reads. It
does not establish a gain for occasional clicks. Keep the short negative
result, preserve Node admission and test errors and timeouts separately
before considering any route change.
