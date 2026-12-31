# Citations with a saved finding

R3-3a23 · Parent `6bde1c56`. Repeat the [two-turn gate](recheck.md)
with one Knowledge finding citing a real file in a separate directory.
Use the same release builds, host, alternating order, fresh JSON homes,
warm cache and zero provider delay. No approved examples or vectors.
The preload records watch opens and closes only for the cited directory.
Check for a single live watch before shutdown and byte-identical metadata
and body. No file contents, paths or prompts are logged.

```sh
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT" --warm --populated --control
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT" --warm --populated
python -m unittest discover -s scripts/perf -p 'test_runtime*.py'
```

| Milliseconds | Proxy median | Private median | Paired change | Max absolute control difference |
|---|---:|---:|---:|---:|
| Citation | 130.24 | 1.41 | −125.35 | 132.17 |
| Submit to text | 119.26 | 227.82 | +108.56 | 16.36 |
| Launch to text | 788.17 | 793.42 | +3.18 | 281.19 |
| Submit to verified save | 166.68 | 275.27 | +94.24 | 29.44 |
| Repeat submit to text | 45.20 | 41.43 | +0.80 | 27.10 |
| Repeat submit to verified save | 66.39 | 70.55 | +1.81 | 84.03 |

[Unchanged pairs](popgate-control.json) · [Comparison](popgate-comparison.json)

**Block launcher selection.** Citation reduction cleared 10% but stayed
inside the largest unchanged difference. First submit to text ranged
from 106.27 to 412.14 ms across the two builds. The paired increase broke
the local limit even though launch to text and repeat medians passed.
Check why watcher setup requests Git versions when it uses only root paths.

Without the observer the required marker was missing. All 20 timed launches
then passed source ownership, watch and finding checks. All 40 saved turns
matched streaming. Seventeen harness tests passed, including rejection
of a closed watch and a modified finding. No CPU or memory claim.
Omit the populated option to revert the fixture. No product change.
