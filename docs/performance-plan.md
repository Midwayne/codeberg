# Performance, memory and CPU plan

Ordered by user experience: first what users feel (search stalls, slow
results after an edit, slow startup, a busy laptop), then memory and CPU
reduction, then remote backends and micro-optimizations. Every item comes
from code review, not measurement, so each one must be proven before it lands.

## Rules for every item

1. Follow `AGENTS.md`: write a failing test first, keep Rust modules focused
   (~200 lines), and keep `cargo fmt` and `make daemon-lint` clean.
2. **Evidence:** state the claim and record a baseline with the P0-2 harness on the
   parent commit. Apply the change, re-run 3–5 trials, and compare medians. Keep it only if
   it improves outside noise and `make check` (plus `make agent-check` for TS
   items) stays green; otherwise revert and record the negative result here.
3. Line numbers are approximate; the tree was mid-refactor when this was
   written. Locate by symbol.
4. When behaviour, defaults or settings change, update the user-facing docs
   in `agent/web-ui/src/docs/content/` and add one line to `CHANGELOG.md`.
5. When goals conflict, favour responsiveness: user queries beat background
   indexing, and the machine must stay usable while indexing.

## P0 — prerequisites

| ID | Change | Where | Why | Done when |
|---|---|---|---|---|
| P0-1 | Finish the in-progress refactor so the backend compiles (`worker.prefill` removed but still called; `Neighbors::search(&Query{..})` and `vectors::Namespace` don't exist yet) | `backend/src/index/publication.rs`, `index/search/mod.rs`, `index/vectors/mod.rs`, `index/mod.rs` | Nothing can be measured until it builds | `make check` green |
| P0-2 | Baseline harness: cold index time, file-save→searchable latency, search/hybrid/`trace_path` p50/p99 (idle and during indexing), startup time to first answer, peak and steady RSS, CPU-seconds per save, idle CPU over 10 min. Run on this repo and one large repo (≥100k chunks) | New `backend/benches/` or harness script | Required evidence for every item below | Repeatable numbers recorded in this file |
| P0-3 | Tune the release profile: `lto = "thin"`, `codegen-units = 1` (measure `panic = "abort"` separately) | Root `Cargo.toml` | Cheap CPU win across the board | Bench shows a gain, or reverted |

## P1 — what users feel (latency, stalls, freshness)

| ID | Change | Where | User benefit | Verify with |
|---|---|---|---|---|
| P1-1 | Clone the `Arc<Index>` out of the snapshot lock and drop the guard before doing work (or use `arc-swap`) | `api/tools.rs:~39`, `api/mod.rs:~152`, `index/watch.rs:~84` | Searches no longer freeze while an update is being published | p99 search during indexing |
| P1-2 | Drop watcher events under skipped directories (`target/`, `node_modules`, …) and for non-indexable extensions (keep directory events for renames); apply the 4096 cap only to relevant paths | `index/watch.rs:~25-35, ~129-139` | No re-indexing or fan noise during builds and `npm install` | CPU-seconds during `cargo build` |
| P1-3 | Update the local vector index incrementally (remove old IDs, add new ones); rebuild only when >~20% is deleted | `index/publication.rs:~65`, `index/vectors/mod.rs`, `vectors/local.rs:~34` | Edits become searchable in ms instead of seconds | Save→searchable latency |
| P1-4 | Embedding cache as an append-only log, cheap checksum (crc32c/xxh3), compact on startup or when >50% dead | `embeddings/cache.rs:~94-123` | Less disk churn and latency on every save | IO bytes and latency per save |
| P1-5 | Save the parsed snapshot after publication, debounced (≤ once per 30 s), in a binary format, sharded per repo or file | `index/refresh.rs:~53`, `index/snapshot.rs`, `watch/update.rs:~83` | Updates go live sooner; faster startup | Save→searchable latency, startup |
| P1-6 | Build the graph once per snapshot (`OnceLock`) with adjacency lists and a symbol→ids map; `trace_path` BFS over the adjacency lists; cap `max_depth` | `index/graph/mod.rs:~92`, `graph/trace.rs:~96` | Graph tools respond instantly; no runaway depth | `trace_path` / `find_references` p50 |
| P1-7 | Hybrid lexical and `find_references` search in-memory chunk text (then a token/trigram index) instead of disk | `index/search/lexical.rs:~107`, `graph/references.rs:~62` | Hybrid search goes from seconds to ms on big repos | Hybrid p50 with a rare term |
| P1-8 | `grep` tool: `grep-searcher` + `grep-regex` with a parallel walk, sort capped hits | `workspace/scan.rs:~139` | Faster grep for the agent | Grep p50 |
| P1-9 | Separate query embedding from indexing (query-only session or priority lock); don't hold the worker lock across whole loops | `index/search/mod.rs:~49`, `index/publication.rs` | Search stays fast while indexing | p99 search during indexing |
| P1-10 | Small LRU (~256) for query embeddings, outside the worker lock | `embeddings/mod.rs:~84` | Repeated/retried queries are instant | Repeated-query latency |
| P1-11 | After idle unload, reload the model in the background when activity resumes (keep memory saving when idle) | `embeddings/mod.rs:~130`, `embeddings/runtime.rs` | No multi-second first query after idle | First query after idle |
| P1-12 | O(1)/indexed lookups: `get_chunk` by id map, `file_outline` via `files.get`, `find_symbol`/`search_graph` with a lowercase symbol index ranked exact > prefix > substring, per-repo counts precomputed for `/health` | `index/symbols.rs`, `api/mod.rs:~78` | Faster tools and better `find_symbol` results (exact matches no longer cut off) | Tool p50; recall test for exact match |
| P1-13 | Run hybrid's lexical match and embedding in parallel | `index/search/hybrid.rs` | Hybrid ≈ max instead of sum | Hybrid p50 |
| P1-14 | Startup: persist `(stamp, size)` and trust a match; parallelize read/hash/parse with thread-local parsers (deterministic IDs by sorted path) | `index/mod.rs` (`stamp` is `serde(skip)`), `index/refresh.rs:~42-48, ~127` | App ready to answer much sooner after launch | Startup to first answer |
| P1-15 | Incremental refresh: re-stat only changed paths; walk only changed directories; full parallel walk only on poll/overflow | `index/refresh.rs:~42` | Save→searchable no longer grows with project size | Save latency on 100k files |
| P1-16 | Batch embedding for incremental updates (collect misses, `embed_batch`) | `index/publication.rs:~25` | Branch switches and pulls re-index faster | Time after a large checkout |
| P1-17 | Keep cache vectors across branch switches (generation/LRU retention with a size cap); move `retain` after the dirty check | `embeddings/cache.rs:~95` | Switching back to a branch doesn't re-embed | Re-embed count after switch-back |
| P1-18 | Adaptive debounce: wait for ~250 ms of quiet, cap at ~2 s | `watch/update.rs:~104` | One update per checkout instead of several | Refresh count per checkout |
| P1-19 | Shorten locks held during IO: replace the `stopped` mutex around HNSW build, remote publish, cache save and snapshot write with an `AtomicBool` plus a short commit lock | `index/publication.rs`, `index/snapshot.rs`, `index/watch.rs:~154` | Project switching and quitting aren't blocked by indexing | Time to switch project during indexing |
| P1-20 | Run background indexing at lower priority / bounded threads; full threads only for the first cold index | `embeddings/onnx.rs`, indexing threads | Laptop stays responsive while indexing | Search p99 and UI smoothness while indexing |
| P1-21 | Web UI: virtualize or `content-visibility` long transcripts; memoize message rows | `agent/web-ui/src/components/chat/` | Long chats stay smooth | Frame time on a 500-message chat |
| P1-22 | Web UI: pause all polling when the tab is hidden; move frequent polls (canvas 1 s, tool settings 1.5 s, learning status 2 s, schedules/learnings 5 s) to server push where practical | `web-ui/src/canvas/scene-poll.ts`, `lib/use-tool-settings.ts`, `lib/learning-status.ts`, `lib/use-scheduled-runs.ts`, `lib/use-codebase-learnings.ts`, `components/learning-portable.tsx` | Less background CPU and battery drain | Idle CPU with tab open and hidden |
| P1-23 | Session saves append messages instead of reloading and rewriting the whole chat JSON | `agent/src/web/sessions/writing.ts` | Long chats don't slow down per message | Save time vs chat length |

## P2 — memory and CPU reduction

| ID | Change | Where | Benefit | Verify with |
|---|---|---|---|---|
| P2-1 | Stop keeping f32 vectors per chunk; keep vectors outside `Chunk`; store the cache as i8 or f16 (the index already quantizes to i8) | `index/mod.rs` (`Chunk.vector`), `embeddings/cache.rs`, `vectors/local.rs` | ~4x less vector memory | Steady RSS; recall unchanged on eval |
| P2-2 | Remove the deep copy when attaching vectors (`Arc::make_mut`) — falls out of P2-1 | `index/publication.rs:~89`, `watch/update.rs:~75` | ~2x lower startup peak | Peak RSS at startup |
| P2-3 | Store chunk text once per file (or read on demand) and slice by `range`; nested class/method chunks stop duplicating text | `index/mod.rs` (`Chunk.body`), `index/parsing/` | 2–5x less text memory | Steady RSS |
| P2-4 | Move `repo`/`path` to `Source` or intern as `Arc<str>`/`Arc<Path>`; compact `Scope.bindings` and `calls` | `index/mod.rs`, `parsing/mod.rs:~97`, `graph/resolve.rs:~9` | Smaller index in memory and on disk | RSS, snapshot size |
| P2-5 | Mmap the embedding cache instead of loading every vector into a `HashMap` | `embeddings/cache.rs:~60` | Cache moves out of process memory | RSS, startup |
| P2-6 | Hash each body once (reuse the key from `missing()`) | `index/publication.rs:~81`, `embeddings/mod.rs:~72` | Less CPU at startup | CPU-seconds at startup |
| P2-7 | Cut text to ~512×6 bytes on a char boundary before tokenizing; use `encode_batch` | `embeddings/onnx.rs:~88` | Less CPU on large chunks | Cold embed time |
| P2-8 | Tune ONNX threads and batch size (32–64) for cold index; overlap tokenization with inference; reuse input buffers | `embeddings/onnx.rs`, `config.rs:~109` | Faster first index (balance with P1-20) | Cold embed time, CPU |
| P2-9 | Parallel usearch inserts (`reserve` with threads) | `vectors/local.rs:~34` | Faster full rebuilds | Build time |
| P2-10 | Raise the 60 s full rescan to ~10 min, or only on watcher overflow or error | `watch/update.rs:~35` (`CBERG_RESCAN_MS`) | Lower idle CPU | Idle CPU over 10 min |
| P2-11 | Async or buffered module logging instead of `appendFileSync` | `agent/src/core/module-log.ts` | Agent server doesn't pause on log writes | Event-loop lag |
| P2-12 | Move the Node resource monitor (spawns `ps` every 10 s in a worker thread) into the existing Rust sampler | `agent/src/web/resource-worker.ts`, `backend/src/api/resources/sampler.rs` | One less V8 isolate; lower idle CPU | RSS of the Node process; idle CPU |
| P2-13 | `read_file` stops after `end_line` | `workspace/read_file.rs:~84` | Faster context on huge files | Latency on multi-MB files |
| P2-14 | `BufWriter` on the embedding child's stdin | `embeddings/process.rs:~70` | Fewer syscalls (Python backend) | Embed throughput |

## P3 — remote vector backends

| ID | Change | Where | Benefit | Verify with |
|---|---|---|---|---|
| P3-1 | Upsert only new IDs and delete removed ones; Qdrant batches of 256–1000 with several in flight, `wait=true` only on the last | `vectors/remote.rs:~40`, `vectors/qdrant.rs:~59` | Edits sync in seconds, not minutes | Sync time per save |
| P3-2 | pgvector: `COPY … BINARY` or `unnest` bulk insert; create an HNSW index; `ORDER BY embedding <=> $1 LIMIT k`; small connection pool | `vectors/pgvector.rs` | 10–100x faster queries; concurrent searches | Query p50 at 100k rows |
| P3-3 | Don't send every chunk ID per query: no filter when unfiltered; payload filters (repo/path/kind) otherwise | `vectors/mod.rs:~79`, `vectors/qdrant.rs:~92`, `vectors/pgvector.rs:~52` | Remote search from seconds to ~50 ms | Query p50 |

## P4 — small wins (only if the bench shows a gain)

| ID | Change | Where |
|---|---|---|
| P4-1 | Filtered local search: brute force when the filter is <~5% selective, otherwise raise `expansion_search` | `vectors/mod.rs:~69`, `vectors/local.rs:~24` |
| P4-2 | i8 distance metric accumulates in `i32` (vectorizable), or return to the native metric with a zero-norm guard | `vectors/local.rs:~50-80` |
| P4-3 | BM25 rerank without per-token `String` allocation | `index/search/rank.rs` |
| P4-4 | `sort_by_cached_key` instead of allocating in comparators; top-k select in `get_architecture` | `search/lexical.rs`, `search/hybrid.rs`, `graph/architecture.rs` |
| P4-5 | Typed `Serialize` response structs instead of `json!` trees | `api/` |
| P4-6 | Snapshot the project list for routing (no `Mutex` + `is_dir` per request) | `projects/routes.rs` |
| P4-7 | Cache the JSON tree-sitter parser instead of creating one per file | `index/parsing/sections.rs:~101` |

## Not doing now

| Item | Reason | Revisit when |
|---|---|---|
| Rewrite the TypeScript agent in Rust | Turn time is dominated by the LLM; ~41k lines on the Vercel AI SDK (providers, MCP, UI stream protocol) would need replacing. Saves roughly the Node baseline (~80–200 MB) at very high cost and risk | After P1/P2, if measurements show Node is the largest remaining process and that matters to users |
