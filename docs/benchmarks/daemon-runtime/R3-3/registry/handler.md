# Deferred project initialization

R3-3a17 · Parent `7f3336bd`. Use the [first-use protocol](first.md)
with the same fresh homes, launcher, release daemon and zero demo delay.
The TypeScript trial keeps project admission and daemon tools but bypasses
project handler creation for the first citation. Both TypeScript paths
must call read_file. The private reader must avoid it.

Compare the normal proxy and a TypeScript source handler that bypasses
project runtime creation. Keep the original daemon tool calls on both.
Use fresh five-pair controls and the same first-answer limits as R3-3a16.
A submit-to-text increase outside control noise supports a contribution
from project initialization. This alone cannot attribute the entire regression.

## Results

| Five pairs in ms | Proxy submit to text, median (range) | B submit to text, median (range) | Paired submit change | Paired citation change | Paired launch to text change |
|---|---:|---:|---:|---:|---:|
| [Unchanged control](handler-control.json) | 156.09 (110.81–250.41) | 200.11 (142.60–255.71) | −13.49 | +22.47 | −241.22 |
| [TypeScript trial](handler-simple.json) | 133.00 (108.82–146.16) | 257.74 (241.45–462.26) | +132.63 | −213.84 | −19.64 |
| [Private reader](handler-private.json) | 172.00 (107.52–284.65) | 318.02 (209.57–348.78) | +134.64 | −158.82 | −34.90 |

**Keep launcher selection blocked.** Both submit increases exceeded the
118.30 ms maximum absolute unchanged difference. The TypeScript result
shows that moving the file lookup into Rust is unnecessary to reproduce
the regression. Both candidates defer the project handler. Measure
construction and recovery separately before changing initialization.

The maximum unchanged citation difference was 166.39 ms. Only the
TypeScript citation improvement cleared it in this run. Neither launch
to text change exceeded the 687.84 ms guard. No idle or CPU claim.

## Reproduce

Use the ordinary stack as RELEASE_ROOT. Prepare SIMPLE as in the
[TypeScript comparison](long.md#reproduce), applying only simple.patch.
The first control rejected the missing option. Pointing the simple option
at the ordinary build then failed the marker check. All 30 measured
launches had the expected source, owner and saved answer.

```sh
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT" --control
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT" --simple-root "$SIMPLE"
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT"
```

Use the unmodified agent to roll back. No change to the packaged route.
