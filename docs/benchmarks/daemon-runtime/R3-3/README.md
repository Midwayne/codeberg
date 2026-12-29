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

## Offline citation reader

Parent `4743fef1`. Reuse keyed root parsing, scoped path resolution and
the daemon's capped file reader. Prefer the innermost explicit root before
an explicit key. Fall back to the literal relative path, preserving catalog
order and selecting the first file with enough lines. Retry a truncated
read with 200 lines of context and finally the cited line if necessary.

```sh
make check
cargo build --locked --release --all-features --example citation_compare
python -m scripts.perf.runtime_citation_compare "$LAUNCHER" --root "$RELEASE_ROOT"
```

The Rust tests first failed without the reader. They cover an eligible
copy beyond the first eight roots and a literal path beginning with a key.
Use only the stopped synthetic trees for comparison. The reader performs
serial filesystem calls and retains matching windows until selection.
It does not handle browser cancellation or coordinate project deletion.
Keep the existing web handler. Revert the example, comparison and module
together. No latency claim.

All 28 offline comparisons matched live responses. The six invalid-query
checks remain at the HTTP boundary. Formatting, Clippy, 169 Rust tests and
14 harness tests passed. One macOS-only test skipped.
