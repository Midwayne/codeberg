# Citation timing after empty scans

R3-3a22 · Parent `9dd231cb`. Compare the ordinary proxy and the private
source reader with the same optimized agent on both sides. Retain the
[first-use criteria](first.md#criterion) and add a separate two-turn run.
Limit each repeat-answer increase to the smaller of the unchanged maximum
and the [R0 reference](../../R0-2a/unchanged/README.md) of 101.60 ms for
text and 174.20 ms for verified save.

## Results

| Run, milliseconds | Proxy median | Private median | Paired change | Max absolute control difference |
|---|---:|---:|---:|---:|
| One turn · citation | 62.54 | 1.44 | −58.94 | 15.20 |
| Submit to first text | 149.83 | 177.85 | +31.05 | 41.27 |
| Launch to first text | 748.78 | 711.15 | −56.36 | 336.86 |
| Submit to save | 203.55 | 217.79 | +41.76 | 63.41 |
| Two turns · citation | 78.95 | 1.52 | −72.65 | 29.46 |
| Submit to first text | 148.96 | 190.86 | +63.85 | 66.68 |
| Launch to first text | 879.22 | 781.36 | −37.14 | 362.99 |
| Submit to save | 206.11 | 244.39 | +56.67 | 108.05 |
| Repeat submit to text | 50.59 | 52.32 | +9.52 | 22.09 |
| Repeat submit to save | 95.36 | 80.07 | +0.99 | 96.45 |

[One-turn control](recheck-control.json) · [Comparison](recheck-comparison.json)
· [Two-turn control](warm-control.json) · [Comparison](warm-comparison.json)

Both citation reductions exceeded control variation and 10% of proxy time.
All checked answer medians stayed within the limits, narrowly for the first
submission in the two-turn set. Individual differences were larger, up to
215.09 ms for first text in the single-turn comparison. The two-turn
repeat save ranged from 64.84 to 278.23 ms across both builds. No broad
latency, memory, idle or CPU conclusion. Keep launcher selection gated.
A project with findings may defer more work to the first question.

## Reproduce

Use the [same host and release setup](empty.md#measurement), without the
Git wrapper. The launcher starts Node in both cases. Only B in comparison
runs adds the private reader flag through a temporary package. Alternate
five pairs with fresh two-project JSON homes, no Knowledge findings or
approved examples, no vectors, warm OS cache and zero demo delay.

```sh
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT" --control
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT" --warm --control
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT" --warm
python -m scripts.perf.runtime_citation_stack "$LAUNCHER" --root "$RELEASE_ROOT"
python -m unittest discover -s scripts/perf -p 'test_runtime*.py'
```

The new test first failed without the verifier. A scratch smoke run needed
the observer next to the harness. All 16 tests then passed. All 40 timed
launches produced the expected citation through the expected owner. All
60 streamed answers matched disk. The compact second request retained the
first turn, used a new run ID and appended exactly two messages. The stack
replay checked reads with paused Node, disconnect, deletion, project errors
and timeout on both paths (15.01 and 15.02 seconds). Returning to proxy
required only removing the fixture flag. No product changes to revert.
