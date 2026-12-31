# Empty Knowledge scans

R3-3a20 · Parent `89bdcaa5`. The [startup trace](learning.md) identified
three repository version requests before the first answer. One scan and
two watcher synchronizations each read branch and commit for two roots.
Expect 12 fewer Git processes on empty input. Require the median paired
reduction to exceed unchanged variation. Reject a paired median increase
in submit-to-text time above the smaller of 184 ms and the largest absolute
unchanged difference. Only report timing wins outside control noise.

## Measurement

Use the [integrated release environment](integrated.md#reproduce) with
two uninstrumented agent builds. Linux 6.18.64 on AMD EPYC 9V74, two CPUs,
8 GiB, Node 24.22.3, Go 1.27.4 and Rust 1.101.0. Build the same launcher
and release daemon for both stacks. Build each agent with
`npm run build --prefix agent`. Use the candidate harness for both.

```sh
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$A"
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$B"
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$A" --populated
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$B" --populated
```

Alternate five AB/BA pairs with fresh two-project JSON homes and warm
file cache. Both stacks use the private source reader via a temporary
launcher fixture. The [first-use replay](first.md) checks response
ownership, content, demo stream and durable answer. A shell wrapper
counts Git rev-parse invocations before forwarding to Git. Both roots
are ordinary directories without Git history. Times include wrapper
overhead. The populated fixture adds one artifact citing a real file
without interaction history, so there is no model work to enqueue.

## Results

| Fixture | Git calls A / B | Submit to text A / B (ms) | Paired delta (ms) | Launch to text paired delta (ms) |
|---|---:|---:|---:|---:|
| [Empty control](empty-control.json) | 20 / 20 | 399.22 / 312.74 | +4.37 | −155.78 |
| [Empty](empty-comparison.json) | 20 / 8 | 328.22 / 261.91 | −78.00 | +72.39 |
| [Populated control](populated-control.json) | 20 / 20 | 428.19 / 530.74 | −11.68 | −235.36 |
| [Populated](populated-comparison.json) | 20 / 20 | 526.10 / 726.26 | +126.88 | −54.51 |
| [Populated repeat](populated-repeat.json) | 20 / 20 | 244.87 / 294.24 | +83.01 | +115.90 |
| [Populated matched layout](populated-matched.json) | 20 / 20 | 273.32 / 251.63 | −20.30 | −53.03 |
| [Empty matched layout](empty-matched.json) | 20 / 8 | 259.72 / 212.85 | −52.19 | −1.89 |

The initial comparison used a copied parent agent and a symlink to the
candidate checkout. The populated result warranted a repeat even within
the threshold. Copying both agent dist directories and package manifests
into separate roots with linked dependencies and web assets did not
reproduce the slowdown. The samples cannot isolate its cause. Populated
reads now start Git after enumerating artifacts, so larger stores remain
a risk. No latency claim. Maximum absolute submit-to-text differences
on the unchanged builds were 187.16 ms empty and 339.53 ms populated.

Keep the reduction of 12 Git processes on every empty comparison against
zero variation. Populated counts stayed unchanged. All 70 launches passed
source, stream and save checks. No CPU, RSS, search or job delay conclusion.
The launcher gate remains closed.

Both regression tests failed on the parent. The watcher test closes the
actual directory handle when references disappear. The empty scan still
synchronizes watches and wakes the worker. `make agent-check` passed with
2,276 tests and 23 skipped, 12 lint tests and a Vite chunk size warning.
Restore the two original parallel reads to revert. Alternating back to
the parent required no data changes.
