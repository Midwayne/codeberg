# First answers and scheduled admission

Parent `401f783d`. Compare the same application using the Node
listener (A) and the opt-in Rust proxy (B). Both still use Node for
admission and journal writes. The isolated Rust comparisons are outside
the measured path. No default or engine change.

Use the [launch setup](../../R0-2a/unchanged/README.md) and a wrapper
that exports `CODEBERG_WEB_RUNTIME=rust` and executes the same launcher.
Use fresh output directories.

```sh
python -m scripts.perf.runtime_bench \
  --a "$LAUNCHER" "$RELEASE_ROOT" --b "$PROXY" "$RELEASE_ROOT" \
  --pairs 5 --chats 90 --inputs 51 --out "$RESULTS/answers"

for pair in 1 2 3 4 5; do
  order=(A B)
  if ((pair % 2 == 0)); then order=(B A); fi
  for side in "${order[@]}"; do
    binary="$LAUNCHER"
    if [[ "$side" == B ]]; then binary="$PROXY"; fi
    python -m scripts.perf.runtime_idle "$binary" --root "$RELEASE_ROOT" \
      --seconds 2 --interval 1 --out "$RESULTS/$pair-$side"
  done
done
```

## Browser answers

[Samples](samples.jsonl) and [summary](summary.json). All ten fresh
JSON launches and twenty answers passed. Chromium opened one of 90
saved chats, each with 51 messages. The demo provider added zero
delay. Each response had to agree with the saved answer. Values are
milliseconds. Paired differences are B minus A.

| Milestone | A median | B median | Paired median | Largest absolute pair | R0-2a screen |
|---|---:|---:|---:|---:|---:|
| Submit to first text | 491.0 | 537.5 | +51.1 | 350.3 | 184.0 |
| Warm submit to text | 253.7 | 271.9 | +26.8 | 152.6 | 101.6 |
| Launch to first text | 2759.09 | 2952.86 | +128.45 | 1657.18 | 687.84 |
| Submit to saved answer | 693.3 | 765.7 | +7.2 | 404.4 | 275.5 |
| Warm submit to saved answer | 418.4 | 446.4 | +28.5 | 304.8 | 174.2 |

The primary submit-to-text paired median and the warm and launch
guards stayed within the preselected R0-2a screens. The proxy's
medians were higher. Individual pairs exceeded every historical
screen. Five noisy pairs cannot establish equivalence or justify
enabling the proxy by default.

## Concurrent runs

Use the [R0-2c busy replay](../../R0-2c/smoke/README.md#busy-replay)
with a 5 ms demo delay and two overlapping interactive runs. The job
is due 1.2 seconds after the planned interactive start. Reject a missing,
duplicate or failed admission or a due time outside that overlap. A
control with just two records failed. Compare with the previous single
4945 ms delay as context only. Two-second tab phases are smoke checks
and provide no idle performance evidence.

[Busy observations](busy.jsonl) include per-process CPU seconds, peak
and final RSS, and context switches. Peak application RSS sums simultaneous
samples and may double count shared mappings. Chromium is separate.
The observer samples every 250 ms and may miss short-lived processes.

| Metric | A median | B median | Paired median | Paired min | Paired max |
|---|---:|---:|---:|---:|---:|
| Scheduled admission lateness (ms) | 5153.00 | 4679.00 | -522.00 | -996.00 | -55.00 |
| Interactive overlap (ms) | 5670.00 | 5600.00 | -70.00 | -170.00 | -5.00 |
| Application CPU (s) | 1.11 | 0.79 | -0.19 | -0.54 | -0.14 |
| Application peak RSS (MiB) | 131.90 | 139.04 | 1.10 | -6.27 | 8.01 |
| Chromium peak RSS (MiB) | 554.33 | 554.18 | -0.15 | -1.61 | 0.95 |

All 30 runs completed. Every job was due during interactive overlap.
The proxy samples had lower admission lateness in all five pairs, but
both paths use the same scheduler. The job still started several
seconds late. This measurement includes startup and polling phase
effects and cannot attribute a gain to the proxy. Keep the scheduler
and routing defaults unchanged. All 14 harness tests passed.
