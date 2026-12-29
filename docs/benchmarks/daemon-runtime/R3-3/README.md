# Local operations

## Cited source replay

Parent `321923a0`. Use a release stack with two isolated projects.
The first has nested roots with a shared file name. The second contains a
different copy. The control expecting the first root for a line beyond its
file length failed. The reader chose the inner copy that contained the line.

```sh
python -m scripts.perf.runtime_citations "$LAUNCHER" --root "$RELEASE_ROOT"
```

Both listeners passed 17 checks each. Compare complete responses for
ambiguous paths, explicit keys, absolute paths under nested roots, links,
the 64 KiB cap and both line window fallbacks. Require 404 for missing
paths and attempted escapes. Reject empty paths and invalid lines. All
14 harness tests passed. No live source changes or timing claim. Remove
the replay to revert.
