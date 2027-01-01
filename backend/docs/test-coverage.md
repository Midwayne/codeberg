# Backend regression coverage

The baseline is `a50529f`. To look up an original case, use
`git show a50529f:daemon/internal/search/hybrid_test.go` or substitute a path
under `core/test` or `core/cmd/cberg-index/test`. The table groups the old
suites by behavior. Several checks share a fixture so they can exercise the
whole request, including parsing, filtering and serialization.

Run `make check` for the Rust suite. The [binary checks](../README.md#find-the-matching-tests)
also need a built daemon. CI runs them separately so process settings, provider
credentials and native libraries stay outside the unit tests.

| Original coverage | Where to look now | Regression examples |
| --- | --- | --- |
| Go search, hybrid tools, C search and pathglob | [Ranking](../src/index/search/tests.rs), [workspace](../tests/api/workspace.rs), [vector](../tests/vector.rs) | Identifier splitting, near ties, original similarity scores, overlap, diversity, context bounds, repository quotas, kind and path filters |
| Go projects, startup, discovery and deletion, C wipe | [Catalog](../tests/api/catalog.rs), [projects](../tests/api/projects.rs), [running daemon](../tests/integration/projects.py) | Duplicate roots, offline directories, stable identity, failed writes, deletion modes, remote cleanup failure, restart and explicit re-add |
| Go folder picker | [Project routes](../tests/api/projects.rs), [Linux picker](../tests/integration/projects.py) | Origin checks, cancellation, invalid selection, concurrent tabs and paths containing shell characters |
| Go workspace, subprocess and pipe, C exclusions, walk and nested roots | [Workspace](../tests/api/workspace.rs), [pipeline](../tests/api/pipeline.rs) | Nested checkout ownership, symlinks, ignored paths, large reads, grep limits, unsafe pipeline stages |
| C chunker, chunk kind, language, hits, bootstrap and watch | [Index API](../tests/api/index.rs), [launch](../tests/launch.rs) | Grammars, structured documents, dense outlines, control characters, file limits, preserved timestamps and deleted IDs |
| C graph extraction, queries, resolution, scope lifecycle and workspace graph | [Graph API](../tests/api/graph.rs), [quality suite](../src/index/graph/quality_tests.rs) | Original fixture budgets, alias changes, replaced modules, ambiguous symbols and cross-root providers with decoys |
| Go Git diff, graph tools and reference coverage | [Graph API](../tests/api/graph.rs), [graph switch](../tests/integration/graph_mode.py) | Multiple hunks, same-name callers across roots, graph and text evidence sharing a limit |
| Go config, HTTP, startup readiness, background tools and Git pull | [Launch](../tests/launch.rs), [API](../tests/api/), [vector](../tests/vector.rs), [daemon settings](../tests/integration/projects.py) | Disabled embeddings despite inherited model settings, malformed arguments, health and tools during startup, local Git updates |
| Go resource collector and endpoints | [History](../src/api/resources.rs), [resource API](../tests/api/resources.rs) | Bounded retention, process snapshots, incremental history and client validation |
| C embed, worker, vectors, warm restart, fingerprint and manifest | [Worker](../src/embeddings/tests.rs), [cache](../src/embeddings/cache/mod.rs), [vector](../tests/vector.rs), [stall](../tests/integration/stall.py), [inference](../tests/integration/inference.py) | Task framing, eviction, invalid batches, child shutdown, cache integrity, changed bodies and models, real inference |
| C index, providers, Qdrant JSON, smoke and engine | [Providers](../tests/integration/providers.py), [comparison](../tests/integration/compare.py) | Live Qdrant and pgvector update and deletion, HTTP behavior with i8, f32 and vectors disabled |

## Boundaries

- The Go socket codec, fake indexer, serial IPC queue, supervisor, restart backoff and dedicated indexer logs disappeared with the separate process. The HTTP tests and worker recovery checks exercise the remaining process boundaries.
- Rust rebuilds graph and chunk state from source. C allocation, hash table internals, parse pool scheduling, binary manifests, socket response buffers and C index upgrade routines have no direct counterpart. The legacy index stays separate from the Rust vector cache.
- The Go size checker belongs to the launcher. Rust formatting and Clippy run in `make check`.
- Native picker automation uses a stand-in Linux dialog. It does not exercise desktop UI on macOS or Windows. CoreML registration requires the macOS runtime. Remote provider and model checks require their respective services or artifacts.
- The resource collector reports filesystem capacity and process usage. The former per-directory disk accounting and hardlink deduplication are outside that contract. The daemon binds to loopback.
