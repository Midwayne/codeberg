# Empty evaluation scans

R3-3a21 · Parent `1c8e1f66`. Check for active held-out examples after
configuration and before requesting project versions. Keep the enabled
check around asynchronous work, the sorted repository snapshot, immutable
task ID and the approval hook. The scheduler stays in TypeScript.

## Criteria

For two roots without approved examples, expect four fewer Git subprocesses
than the parent. Require a paired median reduction greater than unchanged
variation. Limit paired median increases for submit-to-text and launch-to-text
to the smaller of local maximum control variation and the respective
[R0 limits](../../R0-2a/unchanged/README.md) of 184 and 687.84 ms.
Keep routing gated. No acceptance of search, idle or job delay regressions.

## Reproduce

Use the [empty Knowledge fixture](empty.md#measurement) on the same Linux
host. Copy both built agent dist directories and package manifests to
separate release roots. Symlink dependencies and web assets. Use the
unchanged launcher and release daemon. Five alternating pairs per command,
warm file cache, fresh JSON homes, two roots, no vectors, zero demo delay.

```sh
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$A"
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$B"
(cd agent && node_modules/.bin/vitest run src/core/learning/evaluation)
make agent-check
```

## Results

| Metric | A median | B median | Paired B − A | Max absolute control difference |
|---|---:|---:|---:|---:|
| Git rev-parse calls | 8 | 4 | −4 | 0 |
| Submit to first text (ms) | 199.90 | 177.90 | −50.05 | 40.77 |
| Launch to first text (ms) | 695.13 | 791.34 | +37.72 | 217.26 |
| Submit to verified save (ms) | 241.78 | 223.27 | −48.07 | 48.00 |

[Unchanged pairs](eval-control.json) · [Comparison pairs](eval-comparison.json)

All 20 launches matched the private source owner, returned file, streamed
text and persisted answer. Keep the four-call reduction. The submit-to-text
difference exceeded local control noise in this fixture. The Git wrapper
and shared host limit generalization. No measurement of CPU, memory,
concurrent search, job delay or idle behavior here.

The new test initially observed one unnecessary lookup. After approval,
reordering the roots preserved the saved report and did not trigger another
candidate call. All 23 focused evaluation tests passed. Alternating back
to the parent restores eager version reads without conversion. Recheck
first use against the ordinary proxy before considering any routing change.

The full agent and UI check passed with 2,277 tests, 23 skips, 12 lint
tests and the Vite chunk warning. Chromium loaded both guides before
project or model setup with no Node listener. An initial exact section
heading locator timed out. Checking each page title and its changed
content, including the expanded evaluation details, passed.
