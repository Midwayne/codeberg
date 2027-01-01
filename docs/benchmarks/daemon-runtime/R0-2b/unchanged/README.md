# R0-2b · Browser API operations while indexing

[Raw trials](samples.jsonl) · [Paired summary](summary.json) · [Plan](../../../../daemon-runtime-plan.md)

**Question.** Can we measure saved chat changes and concurrent code search
on an active index while checking that mutations stay in the intended project?
All ten trials passed. Every sampled health check reported indexing and
491 nonempty vector searches overlapped the journeys.

## Reproduce

Use the [R0-2a builds and prerequisites](../../R0-2a/unchanged/README.md)
on Linux with readable process I/O counters. Both application builds used
the same sources as parent `26c453a7`. Run from the repository root.

```sh
python -m scripts.perf.runtime_bench --journey browse \
  --a "$LAUNCHER_A" "$CHECKOUT_A" --b "$LAUNCHER_B" "$CHECKOUT_B" \
  --pairs 5 --chats 90 --inputs 51 --out "$NEW_RESULTS_DIRECTORY"
```

The paired command accepts the same build paths as launch. Browse runs the
two servers directly so the daemon can use the deterministic embedding
worker with a simulated 2 ms delay per text. No model download or API keys.
Chromium fetches the real browser API from the same origin with explicit
project headers. These timings exclude React rendering, navigation and Go
startup. The fixture uses fresh JSON homes without summary sidecars,
uncontrolled OS caches and one shared headless Chromium with a fresh
context per trial. Same host and tools as R0-2a. Order AB, BA, AB, BA, AB.

Once the initial index is ready the harness adds 300 Rust files with ten
functions apiece. It requires indexing before each request and after the
last request. A separate thread checks vector search during this interval
with a 10 ms pause between calls. The harness checks list order, saved
contents, page slice, title search, mutations and deletion. A second project
uses the same chat ID with different data. The harness switches to it,
switches back and verifies its file remains byte-identical after shutdown.

## Results

Median milliseconds for two builds of unchanged application sources.
The last column is the median absolute difference within a pair.

| Measurement | A | B | Difference |
|---|---:|---:|---:|
| First list including handler setup | 353.1 | 389.8 | 74.8 |
| Open | 4.9 | 4.9 | 0.8 |
| Page | 4.4 | 4.9 | 1.8 |
| Chat search | 32.1 | 30.3 | 4.5 |
| Rename | 9.3 | 9.9 | 0.9 |
| Pin | 9.5 | 10.0 | 1.5 |
| Archive | 8.9 | 10.7 | 1.1 |
| Switch project | 40.9 | 42.0 | 4.5 |
| Delete | 5.0 | 5.0 | 1.0 |
| Concurrent search, median per trial | 1.60 | 1.60 | 0.06 |

All journeys transferred 40,112 application body bytes between the browser
and Node, including verification reads. This excludes headers, transport
framing and private worker pipes. Linux reported zero median physical read
bytes for both server processes. Median logical bytes read were 1,080,011 for
Node and 694,012.5 for Rust. Logical reads include sockets, probes and other
work. See `io` for per-process `read_bytes`, `rchar` and `syscr`. Child
processes are excluded. No performance improvement is claimed.

The first smoke fixture had no searchable chunk. Adding an explicit Rust
function made the search check meaningful. Focused unit and live checks
passed. No production code changed. Reverting this checkpoint removes the
browse journey. R0-2c covers the wider process tree and job delays.
