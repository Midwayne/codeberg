# Project roots for source watches

R3-3a24 · Parent `5e2291b9`. Web watcher reconciliation only needs path
membership. Use the same current project roots as the version provider.
Keep realpath and containment checks, periodic source verification and
repository versions for freshness. Callers without a path provider fall
back to the existing version provider.

## Criteria and reproduction

Use the [populated fixture](empty.md#measurement) with matched copied
agent layouts. Require eight fewer Git processes for two watch updates
over two roots, exceeding maximum same-build variation. Reject paired
median increases above local control variation or 184 ms submit to text
and 687.84 ms launch to text. Separately reapply the
[populated routing gate](popgate.md) to the candidate agent with and
without private source routing. The second comparison has no Git wrapper.
Run five alternating pairs per command on the same Linux release stack,
fresh JSON homes, warm OS cache, no vectors and no demo provider delay.

```sh
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$A" --populated
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$B" --populated
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$B" --warm --populated --control
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$B" --warm --populated
make agent-check
```

## Watcher decision

| Metric | Parent median | Candidate median | Paired change | Max absolute control difference |
|---|---:|---:|---:|---:|
| Git calls | 16 | 8 | −8 | 0 |
| Submit to text (ms) | 321.52 | 255.09 | −50.10 | 189.37 |
| Launch to text (ms) | 905.71 | 980.74 | +75.03 | 274.22 |
| Submit to verified save (ms) | 404.84 | 299.53 | −53.38 | 227.64 |

[Control](root-control.json) · [Comparison](root-comparison.json)

Keep the eight-call reduction. Every comparison pair saved eight calls.
Timing differences were within variation. No latency, CPU, RSS, search
or job delay claim. Alternating back to the parent restored the old reads
without changing any stored data.

## Routing decision

| Milliseconds | Proxy median | Private median | Paired change | Max absolute control difference |
|---|---:|---:|---:|---:|
| Citation | 124.00 | 1.49 | −122.65 | 46.62 |
| Submit to text | 171.73 | 358.62 | +216.05 | 131.06 |
| Launch to text | 1095.86 | 1129.47 | +33.61 | 399.10 |
| Submit to verified save | 251.84 | 462.01 | +270.70 | 157.90 |
| Repeat submit to text | 62.71 | 86.56 | +24.83 | 82.40 |
| Repeat submit to verified save | 110.82 | 131.97 | +34.05 | 87.96 |

[Control](rootgate-control.json) · [Comparison](rootgate-comparison.json)

**Keep citation routing gated.** Both stacks used the new watcher. The
private reader saved time opening the source but still deferred project
initialization to the first question. First submit to text ranged from
117.03 to 547.81 ms across both stacks. The paired increase broke both
the local and R0 limits. No additional eager startup or launcher change.

All 40 launches and 60 answers matched. The two-turn replay also verified
the watch and unchanged finding. The new test first left a stale watch.
Stopping the fixture service isolated the test watcher and eliminated
a cleanup race. Twenty-four focused tests passed. Extracting watcher
construction corrected the constructor size lint. All 17 harness tests
passed.

The final agent and UI check passed with 2,278 tests, 23 skips, 12 lint
tests and the Vite chunk warning. Chromium verified Knowledge and
Evaluations before project and model setup, with Node unavailable.
