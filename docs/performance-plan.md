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

| ID | Change | Where | Why | Done when | Status |
|---|---|---|---|---|---|
| P0-1 | Finish the in-progress refactor so the backend compiles (`worker.prefill` removed but still called; `Neighbors::search(&Query{..})` and `vectors::Namespace` don't exist yet) | `backend/src/index/publication.rs`, `index/search/mod.rs`, `index/vectors/mod.rs`, `index/mod.rs` | Nothing can be measured until it builds | `make check` green | [x] Done — tree already built; `make check` green at 48569398 |
| P0-2 | Baseline harness: cold index time, file-save→searchable latency, search/hybrid/`trace_path` p50/p99 (idle and during indexing), startup time to first answer, peak and steady RSS, CPU-seconds per save, idle CPU over 10 min. Run on this repo and one large repo (≥100k chunks) | New `backend/benches/` or harness script | Required evidence for every item below | Repeatable numbers recorded in this file | [x] Done — `scripts/perf/bench.py` (see Evidence) |
| P0-3 | Tune the release profile: `lto = "thin"`, `codegen-units = 1` (measure `panic = "abort"` separately) | Root `Cargo.toml` | Cheap CPU win across the board | Bench shows a gain, or reverted | [-] Rejected: `lto = "thin"` + `codegen-units = 1` showed no gain outside noise (large: `search` p50 1.02 → 1.06 ms, `hybrid` 991 → 1,042 ms, CPU to ready 186 → 190 s; small within ±6%). Reverted; `panic = "abort"` not tried |

## P1 — what users feel (latency, stalls, freshness)

| ID | Change | Where | User benefit | Verify with | Status |
|---|---|---|---|---|---|
| P1-1 | Clone the `Arc<Index>` out of the snapshot lock and drop the guard before doing work (or use `arc-swap`) | `api/tools.rs:~39`, `api/mod.rs:~152`, `index/watch.rs:~84` | Searches no longer freeze while an update is being published | p99 search during indexing | [x] Done (3a155037). Large: `search` p99 while re-indexing 1,535 → 1,084 ms (with P1-9); a held snapshot no longer blocks publishing (test) |
| P1-2 | Drop watcher events under skipped directories (`target/`, `node_modules`, …) and for non-indexable extensions (keep directory events for renames); apply the 4096 cap only to relevant paths | `index/watch.rs:~25-35, ~129-139` | No re-indexing or fan noise during builds and `npm install` | CPU-seconds during `cargo build` | [x] Done (3a155037). Large: daemon CPU while a build writes 3,000 ignored files 0.29 → 0.12 s |
| P1-3 | Update the local vector index incrementally (remove old IDs, add new ones); rebuild only when >~20% is deleted | `index/publication.rs:~65`, `index/vectors/mod.rs`, `vectors/local.rs:~34` | Edits become searchable in ms instead of seconds | Save→searchable latency | [x] Already incremental (add/remove per publish); fa4b8ad3 inserts updated vectors in parallel. 3,000-file re-index on the large corpus: 5.8 → 2.8 s; `search` p99 during it 2.5 → 3.4 ms (the shorter, busier update) |
| P1-4 | Embedding cache as an append-only log, cheap checksum (crc32c/xxh3), compact on startup or when >50% dead | `embeddings/cache.rs:~94-123` | Less disk churn and latency on every save | IO bytes and latency per save | [x] Done (713dcee9): append-only `.rust-v2` with xxh3 record checksums; v1 imported once. Numbers in the batch-2 row |
| P1-5 | Save the parsed snapshot after publication, debounced (≤ once per 30 s), in a binary format, sharded per repo or file | `index/refresh.rs:~53`, `index/snapshot.rs`, `watch/update.rs:~83` | Updates go live sooner; faster startup | Save→searchable latency, startup | [x] Done (3a155037): binary (postcard) snapshot written after publication, ≤ once per 30 s (first save immediate). Not sharded. Large: save → parsed 702 → 251 ms, CPU per save 0.88 → 0.33 s |
| P1-6 | Build the graph once per snapshot (`OnceLock`) with adjacency lists and a symbol→ids map; `trace_path` BFS over the adjacency lists; cap `max_depth` | `index/graph/mod.rs:~92`, `graph/trace.rs:~96` | Graph tools respond instantly; no runaway depth | `trace_path` / `find_references` p50 | [x] Done (3a155037, dd82d3af, de1826a6). Large: `trace_path` p50 14,724 → 1.3 ms; first query after a change (graph build) 16.5 s → 1.3 s by comparing paths as bytes (16.5 → 4.1 s) and resolving on all cores (4.1 → 1.3 s), 3 runs each |
| P1-7 | Hybrid lexical and `find_references` search in-memory chunk text (then a token/trigram index) instead of disk | `index/search/lexical.rs:~107`, `graph/references.rs:~62` | Hybrid search goes from seconds to ms on big repos | Hybrid p50 with a rare term | [x] Done (3660d1cb): hybrid lexical matches and `find_references` search the snapshot's file text in parallel; disk grep only before anything is indexed. Large `find_references`: 1.02–1.10 s → 0.03–0.04 s for rare/absent symbols (3 runs); equivalence test vs disk grep |
| P1-8 | `grep` tool: `grep-searcher` + `grep-regex` with a parallel walk, sort capped hits | `workspace/scan.rs:~139` | Faster grep for the agent | Grep p50 | [x] Done (3a155037). Large: `grep` p50 2,128 → 996 ms; small 122 → 54 ms |
| P1-9 | Separate query embedding from indexing (query-only session or priority lock); don't hold the worker lock across whole loops | `index/search/mod.rs:~49`, `index/publication.rs` | Search stays fast while indexing | p99 search during indexing | [x] Done (3a155037). Large: `search` p99 during re-index 1,535 → 1,084 ms (fake embedder; gain grows with real model latency) |
| P1-10 | Small LRU (~256) for query embeddings, outside the worker lock | `embeddings/mod.rs:~84` | Repeated/retried queries are instant | Repeated-query latency | [x] Done (3a155037). Repeated query p50 0.81 → 0.66 ms with the zero-cost fake embedder; skips the model entirely (test `repeated_queries_skip_the_model`) |
| P1-11 | After idle unload, reload the model in the background when activity resumes (keep memory saving when idle) | `embeddings/mod.rs:~130`, `embeddings/runtime.rs` | No multi-second first query after idle | First query after idle | [x] Done (3a155037); test `activity_reloads_an_idle_model_in_the_background`. Not benchmarked: idle unload takes 5 min |
| P1-12 | O(1)/indexed lookups: `get_chunk` by id map, `file_outline` via `files.get`, `find_symbol`/`search_graph` with a lowercase symbol index ranked exact > prefix > substring, per-repo counts precomputed for `/health` | `index/symbols.rs`, `api/mod.rs:~78` | Faster tools and better `find_symbol` results (exact matches no longer cut off) | Tool p50; recall test for exact match | [x] Done (3a155037). Large: `find_symbol` p50 23.9 → 3.8 ms, `file_outline` 23.8 → 0.65 ms, `get_chunk` 1.14 → 0.61 ms. First lookup after a change builds the index (p99 ≈ 91 ms). Exact > prefix > substring (test) |
| P1-13 | Run hybrid's lexical match and embedding in parallel | `index/search/hybrid.rs` | Hybrid ≈ max instead of sum | Hybrid p50 | [x] Done (3a155037). Large: `hybrid_search` p50 2,258 → 991 ms (with P1-8) |
| P1-14 | Startup: persist `(stamp, size)` and trust a match; parallelize read/hash/parse with thread-local parsers (deterministic IDs by sorted path) | `index/mod.rs` (`stamp` is `serde(skip)`), `index/refresh.rs:~42-48, ~127` | App ready to answer much sooner after launch | Startup to first answer | [~] Partial (3a155037): parallel read/hash/parse with per-thread parsers, xxh3 digests, IDs committed in path order. Large: first answer 56.1 → 6.6 s, restart ready 93.0 → 11.6 s. Trusting (stamp, size) rejected: breaks the offline same-size, same-mtime edit guarantee (`restart_reuses_unchanged_ids_and_reconciles_offline_edits_without_vectors`) |
| P1-15 | Incremental refresh: re-stat only changed paths; walk only changed directories; full parallel walk only on poll/overflow | `index/refresh.rs:~42` | Save→searchable no longer grows with project size | Save latency on 100k files | [x] Mostly already in place (path-scoped rescans); full walks now parse in parallel |
| P1-16 | Batch embedding for incremental updates (collect misses, `embed_batch`) | `index/publication.rs:~25` | Branch switches and pulls re-index faster | Time after a large checkout | [x] Already in place (`embed_batch` for incremental updates) |
| P1-17 | Keep cache vectors across branch switches (generation/LRU retention with a size cap); move `retain` after the dirty check | `embeddings/cache.rs:~95` | Switching back to a branch doesn't re-embed | Re-embed count after switch-back | [x] Done (713dcee9): unused vectors kept LRU up to max(live, 4096) extra; nothing-new saves return first (test `unused_vectors_are_kept_until_the_cap_then_least_recent_first`) |
| P1-18 | Adaptive debounce: wait for ~250 ms of quiet, cap at ~2 s | `watch/update.rs:~104` | One update per checkout instead of several | Refresh count per checkout | [x] Done (3a155037): 100 ms quiet, 2 s cap, never slower than before for one save. Small save → searchable 203 → 156 ms |
| P1-19 | Shorten locks held during IO: replace the `stopped` mutex around HNSW build, remote publish, cache save and snapshot write with an `AtomicBool` plus a short commit lock | `index/publication.rs`, `index/snapshot.rs`, `index/watch.rs:~154` | Project switching and quitting aren't blocked by indexing | Time to switch project during indexing | [x] Done (3a155037): atomic stop flag; only cache/snapshot/remote writes hold the commit lock (test) |
| P1-20 | Run background indexing at lower priority / bounded threads; full threads only for the first cold index | `embeddings/onnx.rs`, indexing threads | Laptop stays responsive while indexing | Search p99 and UI smoothness while indexing | [x] Done (7e79e883). Re-indexing 3,000 renamed files on the large corpus (3 trials, same code with and without the background pool): `search` p99 during re-index 11.3 → 3.4 ms, `find_symbol` p99 14.6 → 8.3 ms; re-index takes 1.5 → 2.8 s by design. With 300 files the difference is within noise |
| P1-21 | Web UI: virtualize or `content-visibility` long transcripts; memoize message rows | `agent/web-ui/src/components/chat/` | Long chats stay smooth | Frame time on a 500-message chat | [x] Already in place: message rows are memoized (`MessageList`, `Message`) and assistant replies use `content-visibility: auto` with an intrinsic size |
| P1-22 | Web UI: pause all polling when the tab is hidden; move frequent polls (canvas 1 s, tool settings 1.5 s, learning status 2 s, schedules/learnings 5 s) to server push where practical | `web-ui/src/canvas/scene-poll.ts`, `lib/use-tool-settings.ts`, `lib/learning-status.ts`, `lib/use-scheduled-runs.ts`, `lib/use-codebase-learnings.ts`, `components/learning-portable.tsx` | Less background CPU and battery drain | Idle CPU with tab open and hidden | [~] Partial (fc5ede0f): every `startPoll` poll (canvas, learning status, project status, context stats, updates, resources) skips timed requests while the tab is hidden and loads on return (test). Server push not done |
| P1-23 | Session saves append messages instead of reloading and rewriting the whole chat JSON | `agent/src/web/sessions/writing.ts` | Long chats don't slow down per message | Save time vs chat length | [ ] Deferred: needs an append-only chat format with compaction and migration across reading, search and deletion; too risky unattended |

## P2 — memory and CPU reduction

| ID | Change | Where | Benefit | Verify with | Status |
|---|---|---|---|---|---|
| P2-1 | Stop keeping f32 vectors per chunk; keep vectors outside `Chunk`; store the cache as i8 or f16 (the index already quantizes to i8) | `index/mod.rs` (`Chunk.vector`), `embeddings/cache.rs`, `vectors/local.rs` | ~4x less vector memory | Steady RSS; recall unchanged on eval | [x] Done (713dcee9): vectors live only in the cache as f16 |
| P2-2 | Remove the deep copy when attaching vectors (`Arc::make_mut`) — falls out of P2-1 | `index/publication.rs:~89`, `watch/update.rs:~75` | ~2x lower startup peak | Peak RSS at startup | [x] Done (713dcee9): no deep copy when vectors arrive |
| P2-3 | Store chunk text once per file (or read on demand) and slice by `range`; nested class/method chunks stop duplicating text | `index/mod.rs` (`Chunk.body`), `index/parsing/` | 2–5x less text memory | Steady RSS | [x] Kept (199bc960) though it does not save memory alone: with P2-4, large steady RSS 1,791 → 1,861 MiB (+4%; whole files cost more than chunk bodies). Kept because P1-7 searches this text: `find_references` 1.05 s → 0.04 s |
| P2-4 | Move `repo`/`path` to `Source` or intern as `Arc<str>`/`Arc<Path>`; compact `Scope.bindings` and `calls` | `index/mod.rs`, `parsing/mod.rs:~97`, `graph/resolve.rs:~9` | Smaller index in memory and on disk | RSS, snapshot size | [x] Done (901ede6f): shared `Arc<str>`/`Arc<Path>` per file. Measured together with P2-3 (see there); `Scope.bindings`/`calls` not compacted |
| P2-5 | Mmap the embedding cache instead of loading every vector into a `HashMap` | `embeddings/cache.rs:~60` | Cache moves out of process memory | RSS, startup | [x] Done (713dcee9): cache read through `memmap2` |
| P2-6 | Hash each body once (reuse the key from `missing()`) | `index/publication.rs:~81`, `embeddings/mod.rs:~72` | Less CPU at startup | CPU-seconds at startup | [x] Done (3a155037, then keys computed at parse time in 713dcee9) |
| P2-7 | Cut text to ~512×6 bytes on a char boundary before tokenizing; use `encode_batch` | `embeddings/onnx.rs:~88` | Less CPU on large chunks | Cold embed time | [x] Done: prefix of 512×6 bytes on a char boundary, `encode_batch`. Tokenizing 300 source files (>3 KiB) with the Qwen3 tokenizer: 1.15 s → 0.07 s (5 runs); first 511 tokens identical for all 300. End-to-end ONNX not measured (no ONNX runtime/model on the bench machine) |
| P2-8 | Tune ONNX threads and batch size (32–64) for cold index; overlap tokenization with inference; reuse input buffers | `embeddings/onnx.rs`, `config.rs:~109` | Faster first index (balance with P1-20) | Cold embed time, CPU | [ ] Blocked: no ONNX runtime or model on the bench machine to measure thread and batch settings |
| P2-9 | Parallel usearch inserts (`reserve` with threads) | `vectors/local.rs:~34` | Faster full rebuilds | Build time | [x] Done (3a155037). Large: ready 144.8 → 19.0 s (with P1-14), CPU to ready 147 → 186 s (parallel overhead) |
| P2-10 | Raise the 60 s full rescan to ~10 min, or only on watcher overflow or error | `watch/update.rs:~35` (`CBERG_RESCAN_MS`) | Lower idle CPU | Idle CPU over 10 min | [x] Done (3a155037): 600 s with a watcher, 60 s without. Idle daemon CPU over 10 min on the small corpus: 1.48 → 1.11 s (−25%, one paired run, both daemons side by side) |
| P2-11 | Async or buffered module logging instead of `appendFileSync` | `agent/src/core/module-log.ts` | Agent server doesn't pause on log writes | Event-loop lag | [x] Done (f19f876b): buffered async appends, flushed on shutdown/exit. Caller cost per log line 58–73 µs → 0.34–0.43 µs (10,000 lines × 5 trials) |
| P2-12 | Move the Node resource monitor (spawns `ps` every 10 s in a worker thread) into the existing Rust sampler | `agent/src/web/resource-worker.ts`, `backend/src/api/resources/sampler.rs` | One less V8 isolate; lower idle CPU | RSS of the Node process; idle CPU | [x] Already in place: the Rust sampler serves `/resources`; the Node worker (`resource-worker.ts`) starts only when no daemon endpoint answers (standalone or older daemon) |
| P2-13 | `read_file` stops after `end_line` | `workspace/read_file.rs:~84` | Faster context on huge files | Latency on multi-MB files | [x] Done (3a155037): stops copying after `end_line` and counts the rest with memchr; equivalence test covers every range |
| P2-14 | `BufWriter` on the embedding child's stdin | `embeddings/process.rs:~70` | Fewer syscalls (Python backend) | Embed throughput | [x] Done (3a155037) |

## P3 — remote vector backends

| ID | Change | Where | Benefit | Verify with | Status |
|---|---|---|---|---|---|
| P3-1 | Upsert only new IDs and delete removed ones; Qdrant batches of 256–1000 with several in flight, `wait=true` only on the last | `vectors/remote.rs:~40`, `vectors/qdrant.rs:~59` | Edits sync in seconds, not minutes | Sync time per save | [x] Done (4fce7587). Qdrant, medium corpus (20,910 chunks, 3 trials): vectors published 1.73 → 0.97 s after the parse (ready − first answer); save → searchable 192 → 161 ms; CPU per save 0.06 → 0.02 s |
| P3-2 | pgvector: `COPY … BINARY` or `unnest` bulk insert; create an HNSW index; `ORDER BY embedding <=> $1 LIMIT k`; small connection pool | `vectors/pgvector.rs` | 10–100x faster queries; concurrent searches | Query p50 at 100k rows | [~] Done in part (4fce7587): HNSW index and `ORDER BY <=>` were already in place; inserts now 1,000 rows per `unnest` statement. pgvector, medium corpus (20,910 chunks, 3 trials): ready 27.3 → 14.0 s, save → searchable 188 → 158 ms, CPU per save 0.05 → 0.02 s. No connection pool yet (searches still share one connection) |
| P3-3 | Don't send every chunk ID per query: no filter when unfiltered; payload filters (repo/path/kind) otherwise | `vectors/mod.rs:~79`, `vectors/qdrant.rs:~92`, `vectors/pgvector.rs:~52` | Remote search from seconds to ~50 ms | Query p50 | [~] Partly already in place: unfiltered queries send no IDs, filtered ones try 512 oversampled neighbors first. Payload filters (repo/kind) need a remote schema change and are not done |

## P4 — small wins (only if the bench shows a gain)

| ID | Change | Where | Status |
|---|---|---|---|
| P4-1 | Filtered local search: brute force when the filter is <~5% selective, otherwise raise `expansion_search` | `vectors/mod.rs:~69`, `vectors/local.rs:~24` | [ ] Not started: needs a recall evaluation for selective filters, not just latency |
| P4-2 | i8 distance metric accumulates in `i32` (vectorizable), or return to the native metric with a zero-norm guard | `vectors/local.rs:~50-80` | [x] Done (343b2301). Large: CPU to ready 191 → 102 s and ready 20.9 → 12.1 s (the HNSW build calls this metric constantly); restart ready 14.3 → 5.2 s. Edge-case test for 16,384 dims of −128 |
| P4-3 | BM25 rerank without per-token `String` allocation | `index/search/rank.rs` | [x] Done (343b2301). Small: `search` p50 1.07 → 0.93 ms (−13%), repeated 0.71 → 0.62 ms; large within noise (0.97 → 0.96 ms) |
| P4-4 | `sort_by_cached_key` instead of allocating in comparators; top-k select in `get_architecture` | `search/lexical.rs`, `search/hybrid.rs`, `graph/architecture.rs` | [-] Not landed: the sorts cover at most 64 hits; projected saving is microseconds, below the harness noise |
| P4-5 | Typed `Serialize` response structs instead of `json!` trees | `api/` | [-] Not landed: large refactor of every response with no measurable latency share (`search` p50 ≈ 1 ms end to end) |
| P4-6 | Snapshot the project list for routing (no `Mutex` + `is_dir` per request) | `projects/routes.rs` | [-] Not landed: removes one `stat` per root per request (µs); not measurable with the harness. Tried and reverted |
| P4-7 | Cache the JSON tree-sitter parser instead of creating one per file | `index/parsing/sections.rs:~101` | [-] Reverted (d6ed6cfb): 20,000 JSON files cold-parsed in 2.40 s before vs 2.53 s after (medians of 3), no gain |

## Not doing now

| Item | Reason | Revisit when |
|---|---|---|
| Rewrite the TypeScript agent in Rust | Turn time is dominated by the LLM; ~41k lines on the Vercel AI SDK (providers, MCP, UI stream protocol) would need replacing. Saves roughly the Node baseline (~80–200 MB) at very high cost and risk | After P1/P2, if measurements show Node is the largest remaining process and that matters to users |

## Summary (baseline 48569398 vs. 801345e1, medians of 3)

| Metric | Small before | Small after | Large before | Large after | Large change |
|---|---:|---:|---:|---:|---:|
| First answer after cold start (s) | 1.83 | 0.29 | 56.08 | 5.13 | -91% |
| Ready, vectors published (s) | 2.83 | 0.45 | 144.83 | 11.85 | -92% |
| CPU to ready (s) | 2.33 | 2.35 | 147.32 | 103.04 | -30% |
| Steady RSS after cold index (MiB) | 108.92 | 90.83 | 2,037.00 | 1,864.19 | -8% |
| `search` p50 (ms) | 1.28 | 0.87 | 1.24 | 0.92 | -26% |
| `hybrid_search` p50 (ms) | 124.16 | 1.99 | 2,257.91 | 9.75 | -100% |
| `find_symbol` p50 (ms) | 1.41 | 0.68 | 23.91 | 3.77 | -84% |
| `file_outline` p50 (ms) | 1.10 | 0.53 | 23.80 | 0.63 | -97% |
| `get_chunk` p50 (ms) | 0.83 | 0.54 | 1.14 | 0.57 | -50% |
| `trace_path` p50 (ms) | 34.38 | 0.83 | 14,723.78 | 1.23 | -100% |
| `trace_path` p99, incl. first build (ms) | 39.31 | 41.81 | 16,020.26 | 1,297.17 | -92% |
| `find_references` p50 (ms) | 156.25 | 1.50 | 16,360.18 | 8.19 | -100% |
| `grep` p50 (ms) | 121.70 | 54.33 | 2,127.55 | 977.89 | -54% |
| Save → parsed (ms) | 188.06 | 143.54 | 701.79 | 235.71 | -66% |
| Save → searchable (ms) | 202.89 | 156.62 | 753.41 | 291.90 | -61% |
| CPU per save (s) | 0.05 | 0.01 | 0.88 | 0.26 | -70% |
| CPU while a build writes ignored files (s) | 0.07 | 0.05 | 0.29 | 0.13 | -55% |
| Re-index after editing 300 files (s) | 0.23 | 0.17 | 2.62 | 0.53 | -80% |
| `search` p99 while re-indexing (ms) | 5.88 | 2.60 | 1,535.09 | 95.92 | -94% |
| `find_symbol` p99 while re-indexing (ms) | 1.49 | 1.60 | 27.66 | 91.43 | +231% |
| Idle CPU after the scenarios (s/min) | 0.22 | 0.18 | 0.18 | 0.40 | +122% |
| RSS after the scenarios (MiB) | 165.19 | 108.95 | 2,346.58 | 2,712.52 | +16% |
| Restart: first answer (s) | 0.37 | 0.29 | 3.11 | 1.68 | -46% |
| Restart: ready (s) | 1.23 | 0.36 | 93.01 | 4.66 | -95% |
| Restart peak RSS (MiB) | 100.16 | 69.47 | 2,172.62 | 1,308.98 | -40% |

Follow-up run on 1ac4582b (lookups prepared at the parsed publication, large corpus):
`find_symbol` p99 while re-indexing 91 → 5.9 ms and `search` p99 96 → 2.5 ms, at the
cost of save → searchable 292 → 385 ms (lookups are built before embedding, and only
when the previous snapshot's lookups were used). Raw runs: `final2-*.json`, `final3-*.json`.

Open issues:

- RSS after the scenario sequence on the large corpus is 2.3–2.6 GiB against 2.0 GiB
  before bb31c1d2 (shared lookups and graph between a snapshot's two publications).
  Steady RSS right after indexing is below baseline (1.86 vs 2.04 GiB). Not yet explained;
  allocator retention after the busy scenario is the leading candidate.
- Idle CPU over 30 s after the scenarios includes the deferred snapshot save (P1-5); the
  separate 10-minute idle run (P2-10) is the cleaner measure.
- Not done: P1-23 (chat storage format), P2-8 (needs an ONNX model), P3-3 payload
  filters, the pgvector connection pool, P4-1 (needs a recall evaluation), and the
  server-push half of P1-22.

## Evidence

Status legend: `[x]` done, `[~]` partial or in progress, `[ ]` not started,
`[-]` rejected (reason recorded).

### Method

- Harness: `python3 scripts/perf/bench.py --repo <copy> --trials 3`. Each trial
  starts a fresh daemon with a fresh `CODEBERG_HOME`, so numbers include cold
  indexing. Medians of 3 trials are reported.
- Embeddings come from `scripts/perf/fake_embedder.py` (deterministic hashed
  bag of words, 384 dimensions, no model cost unless `--embed-ms` is set), so
  the numbers measure the daemon itself rather than a model.
- Corpora: **small** = this repository (`git archive`, 6,729 chunks);
  **large** = a copy of the local Cargo registry sources (385 crates, 418,158
  chunks).
- Machine: Apple Silicon, 16 cores, 48 GiB, macOS. Some builds ran at `nice 20`
  alongside benchmarks; nothing else heavy ran during measurement.
- Several items landed together in one commit; each item is judged on the
  metric it targets (for example `trace_path` for P1-6, `grep` for P1-8), which
  the other items in that commit do not touch.

### Baseline (parent commit 48569398, medians of 3)

| Metric | Small | Large |
|---|---:|---:|
| Chunks | 6,729 | 418,158 |
| First answer after cold start | 1.83 s | 56.1 s |
| Ready (vectors published) | 2.83 s | 144.8 s |
| CPU to ready | 2.33 s | 147.3 s |
| Peak / steady RSS | 109 / 109 MiB | 2,238 / 2,037 MiB |
| `search` p50 / p99 | 1.28 / 2.24 ms | 1.24 / 1.81 ms |
| `get_chunk` p50 | 0.83 ms | 1.14 ms |
| `hybrid_search` p50 / p99 | 124 / 165 ms | 2,258 / 3,203 ms |
| `find_symbol` p50 | 1.41 ms | 23.9 ms |
| `file_outline` p50 | 1.10 ms | 23.8 ms |
| `trace_path` p50 / p99 | 34.4 / 39.3 ms | 14,724 / 16,020 ms |
| `find_references` p50 | 156 ms | 16,360 ms |
| `grep` p50 | 122 ms | 2,128 ms |
| Repeated `search` p50 | 0.77 ms | 0.81 ms |
| Save → parsed / searchable | 188 / 203 ms | 702 / 753 ms |
| CPU per save | 0.05 s | 0.88 s |
| Daemon CPU while a build writes 3,000 ignored files | 0.07 s | 0.29 s |
| Re-index after renaming functions in 300 files | 0.23 s | 2.62 s |
| `search` p50 / p99 while re-indexing | 0.63 / 5.9 ms | 1.15 / 1,535 ms |
| Idle CPU | 0.22 s/min | 0.18 s/min |
| Restart: first answer / ready | 0.37 / 1.23 s | 3.11 / 93.0 s |
| Restart peak RSS | 100 MiB | 2,173 MiB |

### Batch 1+2 results (commits 3a155037 and 713dcee9 vs. 48569398)

Medians of 3. Raw trials: `docs/benchmarks/perf-plan/`.

| Metric | Small before | Small after | Large before | Large after | Large change |
|---|---:|---:|---:|---:|---:|
| First answer (s) | 1.83 | 0.38 | 56.08 | 6.61 | -88% |
| Ready (s) | 2.83 | 0.63 | 144.83 | 18.98 | -87% |
| CPU to ready (s) | 2.33 | 3.00 | 147.32 | 186.19 | +26% |
| Peak RSS (MiB) | 109.25 | 88.86 | 2,238.11 | 1,790.83 | -20% |
| Steady RSS (MiB) | 108.92 | 88.84 | 2,037.00 | 1,790.83 | -12% |
| `search` p50 (ms) | 1.28 | 1.03 | 1.24 | 1.01 | -18% |
| `get_chunk` p50 (ms) | 0.83 | 0.56 | 1.14 | 0.61 | -47% |
| `get_chunk` p99 (ms) | 1.32 | 3.31 | 2.59 | 91.48 | +3428% |
| `hybrid_search` p50 (ms) | 124.16 | 55.29 | 2,257.91 | 990.54 | -56% |
| `find_symbol` p50 (ms) | 1.41 | 0.79 | 23.91 | 3.75 | -84% |
| `file_outline` p50 (ms) | 1.10 | 0.56 | 23.80 | 0.65 | -97% |
| `trace_path` p50 (ms) | 34.38 | 0.88 | 14,723.78 | 1.27 | -100% |
| `trace_path` p99 (ms) | 39.31 | 42.22 | 16,020.26 | 15,687.13 | -2% |
| `find_references` p50 (ms) | 156.25 | 54.88 | 16,360.18 | 998.43 | -94% |
| `grep` p50 (ms) | 121.70 | 54.44 | 2,127.55 | 996.34 | -53% |
| Save → parsed (ms) | 188.06 | 141.37 | 701.79 | 251.39 | -64% |
| Save → searchable (ms) | 202.89 | 155.63 | 753.41 | 298.57 | -60% |
| CPU per save (s) | 0.05 | 0.01 | 0.88 | 0.33 | -62% |
| CPU during build noise (s) | 0.07 | 0.05 | 0.29 | 0.12 | -59% |
| Re-index 300 edited files (s) | 0.23 | 0.18 | 2.62 | 1.49 | -43% |
| `search` p99 while re-indexing (ms) | 5.88 | 2.93 | 1,535.09 | 1,084.41 | -29% |
| `find_symbol` p99 while re-indexing (ms) | 1.49 | 3.30 | 27.66 | 91.45 | +231% |
| Idle CPU (s/min) | 0.22 | 0.14 | 0.18 | 0.34 | +89% |
| Idle RSS (MiB) | 165.19 | 99.91 | 2,346.58 | 1,904.55 | -19% |
| Restart first answer (s) | 0.37 | 0.25 | 3.11 | 1.60 | -48% |
| Restart ready (s) | 1.23 | 0.38 | 93.01 | 11.60 | -88% |
| Restart peak RSS (MiB) | 100.16 | 66.89 | 2,172.62 | 1,241.25 | -43% |

Notes:

- p99 for `trace_path`, `get_chunk` and `find_symbol` during re-indexing includes the one
  query per snapshot that builds its graph or lookup tables; later queries hit the cache.
- CPU to ready rose because parsing and the vector graph now use every core; wall time fell.
- Idle CPU on the large corpus includes the deferred snapshot save from the preceding
  scenario (it now happens up to 30 s after publication), so the 30 s window is not a
  clean measure of P2-10.

### Regression found and fixed: graph rebuilt on every save

An intermediate commit (bb31c1d2) also rebuilt the graph after every edit when
the previous snapshot's graph had been used. On the large corpus that took
save → searchable from 299 to 1,946 ms and CPU per save from 0.33 to 4.61 s.
801345e1 keeps the cheap lookup preparation and leaves the graph to its first
query (≈1.3 s on 418k chunks after P1-6). See the final run below.
