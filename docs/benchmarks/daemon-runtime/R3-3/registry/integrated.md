# Integrated citation reader

R3-3a15 · Parent `9d27b04f`. Use the same TypeScript trial as the
[longer comparison](long.md) with the current launcher, daemon and
matching agent. B now uses the actual private reader through a temporary
launcher fixture. No Rust patch or public selection change.

## Criterion

The integrated private reader must improve median paired elapsed time by
more than the largest absolute unchanged pair and 10% of the TypeScript
median. Compare five pairs of 550 successful reads, alternating A and B.
Require correct JSON, stable processes and zero agent read_file calls on B.
No launcher change regardless of the outcome. Maintain all rollout gates.

## Results

| Five pairs, milliseconds per batch | A median (range) | B median (range) | Median paired B − A |
|---|---:|---:|---:|
| [TypeScript twice](integrated-control.json) | 3311.16 (2628.78–5329.10) | 3071.46 (2904.95–4000.52) | +163.11 |
| [TypeScript and private reader](integrated-comparison.json) | 2560.91 (2489.64–3018.63) | 380.78 (351.70–555.31) | −2180.13 |

**Repeated successful reads cleared the threshold.** The median paired
reduction exceeded the largest absolute control difference of 1568.04 ms
and 10% of the TypeScript median. All 11,000 timed responses matched.
Each batch returned 3,361,250 body bytes. No candidate file reads reached
the agent. The prior short workload remains inconclusive.

| Process | Median CPU ms A / B | Median final RSS MiB A / B |
|---|---:|---:|
| Launcher | 0 / 0 | 9.91 / 9.90 |
| Daemon | 670 / 190 | 18.62 / 17.85 |
| Node (MainThread) | 2050 / 0 | 171.04 / 81.91 |

The process sets were stable. The opener exited before sampling.
CPU values use 10 ms ticks. RSS includes shared pages and the samples
cover different durations. No conclusion about idle use, first answer,
startup, concurrent search, jobs or occasional clicks follows from this
batch. The launcher still starts Node and leaves this flag off.

## Reproduce

Use the [release prerequisites](README.md#reproduce) and the same two
fresh JSON projects, no vectors, warmed file cache and 11 successful
cases. Both roots use the same daemon. A has only the TypeScript
[simple patch](simple.patch) and B has the ordinary built agent.
Use the current unmodified launcher on both. Do not apply the historical
registry patches.

```sh
python -m scripts.perf.runtime_citation_bench "$LAUNCHER" --a "$A" --simple --rounds 50 --control
python -m scripts.perf.runtime_citation_bench "$LAUNCHER" --a "$A" --simple --rounds 50 --private --b "$B"
python -m scripts.perf.runtime_citation_stack "$LAUNCHER" --root "$B"
```

The original harness rejected the private option. Run a negative control
by using the regular daemon without the private wrapper on B. The agent
observer detected the file read and invalidated the trial. The observer
is preloaded only in B. It must start and never see a read_file dispatch.
Agent suspension is checked separately in the packaged replay. Remove
the temporary wrapper to roll back. No user data or defaults changed.
