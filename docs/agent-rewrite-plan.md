# Agent performance plan — moving work from TypeScript to Rust

**Reconciled with master at `553120cf` after the performance changes landed.**
The [post-merge comparison](#post-merge-comparison) and
[handoff](performance-handoff.md) cover the results and remaining work.
The [worker runbook](../backend/docs/agent-worker.md) covers activation,
compatibility, recovery and verification. Existing JSON
chats require an explicit offline conversion to switch stores.

The first targets are time spent waiting between tool calls, pauses when
saving or searching long chats, and memory spikes when several agents return
large results. Keep the AI SDK loop in TypeScript. Let the Rust daemon retain
large results and persistent state so callers can request only what they need.

This follows the [performance plan at 755291e](https://github.com/Midwayne/codeberg/blob/755291edc48c402e025ee03bab26556b825605d3/docs/performance-plan.md).
It picks up deferred item P1-23 (incremental chat saves). That branch already
addresses workspace grep, graph and lookup sharing, embedding caches, file
watching, buffered agent logging and resource sampling. Reuse those paths.
The Node resource worker still covers standalone use and older daemons.

## Rules for every item

1. Follow [AGENTS.md](../AGENTS.md). Write a failing regression test first.
   Keep Rust modules focused. Run `cargo fmt --check`, `make daemon-lint`,
   `make check` and `make agent-check` for the affected components.
2. State the claim, benchmark the parent and candidate under identical
   conditions, and compare medians across 3–5 trials. Keep only wins outside
   run-to-run noise. Record regressions and reverted experiments below.
3. Compare with the simplest TS fix. Charge Rust for transport, persistence,
   startup and retained memory. Measure both processes together and separately.
4. Extend the existing HTTP contract in `backend/docs/http.md`. Negotiate
   capabilities and test older daemons. Keep standalone operation working.
   Roll out each path independently and preserve cancellation and errors.
5. Use synthetic fixtures. Keep credentials, real chats and tool output out
   of benchmark artifacts. Scope stored data and references to the owning
   user and session. Never accept arbitrary filesystem paths as references.
6. Update the in-app guide under `agent/web-ui/src/docs/content/` and
   `CHANGELOG.md` when user-visible behaviour, settings or defaults change.

## P0 — prerequisites

| ID | Change | Where | Why | Done when | Status |
|---|---|---|---|---|---|
| P0-1 | Reconcile with the merged performance plan | `docs/performance-plan.md`, `scripts/perf/` | Avoid repeating completed work | Record the merged SHA, remaining gaps and baseline | [x] Integrated master 553120cf at 0e9e5d58. See the [post-merge comparison](#post-merge-comparison) |
| P0-2 | Add deterministic agent replay with a mock provider | `scripts/perf/`, agent test fixtures | Separate local work from model latency | Repeatable workloads cover every row in the benchmark matrix | [x] Synthetic runner and scale matrix |
| P0-3 | Capture current outputs and compatibility cases | Agent and daemon integration tests | Detect changes to model inputs, evidence and stored chats | Replay covers standalone, old daemon, new daemon and interrupted requests | [x] Legacy and native parity fixtures |

## P1 — what users feel

Paths in the tables are relative to `agent/src/` unless otherwise indicated.
Priority reflects user impact. The rollout order below accounts for dependencies.

| ID | Change | Where | Why | Done when | Status |
|---|---|---|---|---|---|
| P1-1 | Expand search hits inside the daemon | `core/tools/search-code.ts`, `core/client.ts` | Remove a second request phase | One request, equivalent ranking and bodies, lower expanded-search latency | [x] 98982318 |
| P1-2 | Budget and spill daemon results at the source | `core/context/{wrap,spill,store}.ts`, `core/message.ts` | Avoid large JSON round trips and temporary strings | Oversized replies stay bounded, full results remain retrievable, peak memory drops | [x] cbd72e79, eligible tools only |
| P1-3 | Move context grep, read and tail to Rust | `core/context/{grep,grep-regex,files,tools}.ts` | Keep context scans off the Node event loop | Faster scans with equivalent matches, limits, isolation and cancellation | [x] cbd72e79 and fb04938f, compatible scans |
| P1-4 | Persist chat deltas transactionally | `web/sessions/{writing,blobs}.ts` | Avoid repeatedly rewriting history | Appending a message writes only changed data and indexes, including after migration | [x] 0fd075ec, opt-in |
| P1-5 | Index conversation search and paginate reads | `web/sessions/reading.ts`, `core/session-search.ts` | Avoid loading every chat for a miss | Indexed search preserves ordering, snippets, scopes and caps with lower p95 | [x] 0fd075ec, opt-in |

### P1-1 — search and expansion

Today `search_code` requests hits, scores query overlap in paths, symbols and
snippets, then issues up to three parallel `get_chunk` calls. Four requests
span two sequential phases. Measure the saved phase separately from ranking.

Add optional expansion to search. Select and read bodies from the same
snapshot. Preserve stop words, overlap weights, stable ties, original hit
order and evidence callbacks. Keep the current limits of three hits, 2,500
characters per body and 6,000 total. Match JS UTF-16 accounting and test
non-ASCII boundaries. Preserve truncation flags and usable hits when a
body is unavailable. Compare concurrent edits with the existing two-step path.

### P1-2 — bounded tool results

Today Node decodes the entire result, renders text, checks compact JSON size
and may write the full text to disk. First benchmark skipping unnecessary
pretty printing in TS. Then let daemon tools accept an output budget and
return small structured results unchanged. For oversized results, persist
the original once and return a preview with an opaque reference, truncation
flag, original byte count and result count where applicable.

A 12 KiB preview of a 2 MiB result would remove about 99.4% of the body
before envelope overhead. Measure actual bytes and allocations. Keep byte
counts separate from model-facing character limits. Test evidence extraction,
terminal recording, replay, batch and script consumers, streaming, disk-full
errors and cleanup. Never replace required structured data with preview text.
Node-produced MCP and browser results can use the store later if measured
savings justify the upload.

### P1-3 — context retrieval

Reuse the Rust workspace search machinery with a separate session root.
Preserve traversal order where it affects capped matches, depth 8, the
2,000-file cap, line numbering, long lines, Unicode boundaries and read
errors. Reject traversal and symlink escapes. Test cancellation during scans.

The current VM regex path has a 250 ms batch timeout and a two-second
search budget. Keep a bounded compatibility path for unsupported JavaScript
expressions and verify matching semantics before enabling native regex.
Consider a per-session index only if repeated scans remain expensive.

### P1-4 and P1-5 — sessions

The current upsert loads JSON, restores blobs, merges state, spills content,
rewrites the record and prunes blobs. Repeated appends can produce quadratic
cumulative writes. Metadata caching helps the sidebar, but a search miss
still visits chats sequentially and restores their messages.

Evaluate embedded SQLite in WAL mode against an incremental file store.
Separate chat metadata, ordered messages and large content references.
Send only changed messages with a revision check. Support edits, truncation,
branching and retry without duplicate messages. Preserve server-run ownership,
manual titles, selected models, pins, archive state and unread flags.

Index recent chats and pinned scopes. Test FTS5 trigram candidates with exact
substring verification against today's locale-sensitive matching. Handle
short queries, punctuation, Unicode, title-only hits and pinned messages.
Keep newest-first order and the 100-result cap. Measure rare hits and misses.

**Migration and rollback**

1. Import existing JSON and blobs idempotently into a separate store.
   Validate message order, metadata and content hashes. Report unreadable
   records and retain originals. Resume safely after a crash.
2. Compare both readers on synthetic and migrated fixtures. Coordinate
   concurrent browser, server and standalone writes with one authoritative
   writer per store. Prevent older clients from silently forking history.
3. Switch only after validation. Test export back to the legacy format
   including post-cutover writes before enabling rollback. Exercise backup,
   restart, deletion, compaction and cleanup of unreferenced blobs.

## P2 — memory, CPU and concurrent execution

| ID | Change | Where | Why | Done when | Status |
|---|---|---|---|---|---|
| P2-1 | Batch daemon-owned tools | `core/tools/batch.ts` | Share snapshots and repeated reads | Faster batches than parallel HTTP calls without starving interactive searches | [x] 0e9db6bb plus timeout and journal integration, four snapshot tools |
| P2-2 | Reuse history accounting across steps | `core/history*.ts`, `core/request-budget/`, `core/agent/history.ts` | Avoid rebuilding unchanged transcripts | Same prompt selection and checkpoints with less preparation time and fewer bytes transferred | [x] fb04938f, incremental history |
| P2-3 | Journal execution events by reference | `core/runs/tools.ts`, `core/context/store.ts` | Avoid persisting the same output repeatedly | Lower write volume and correct recovery after interruption | [x] fb04938f, run-local references |
| P2-4 | Profile bulk dataset and evaluation processing | `core/learning/` | Identify repeated local parsing and aggregation | Port only measured CPU or I/O bottlenecks with identical exports and scores | [x] fb04938f, bulk dataset loading |

### P2-1 — native batches

The agent already uses `Promise.all`. Compare against this concurrent baseline.
Group compatible read-only calls into one proposed `POST /tools/batch`.
Share a snapshot and deduplicate identical reads only when semantics permit.
Bound concurrency and total output. Preserve input order, per-call failures,
deadlines, cancellation and journal events. Keep mixed-tool coordination in
TS. Never replay a partially executed batch blindly.

### P2-2 — history and request budgets

Benchmark cached TS token estimates first. Once incremental session state
exists, evaluate a Rust index keyed by message ID, content hash and accounting
policy. Track role, estimated tokens, serialized size, tool references,
compaction eligibility and checkpoint membership. Invalidate affected entries
on edits, branches, model changes and policy changes.

Send deltas and return a selection plan. Sending the full prompt over HTTP
each step could consume the entire gain. Keep provider-specific message
objects, final request assembly and model summarization in TS. Compare
retained messages, tool call/result pairs and retry behaviour across paths.

### P2-3 — execution journal

Let run events, chat messages and context previews reference the same stored
result where retention rules allow. Commit references only after the payload
is durable. Batch writes within the recovery guarantees. Test crashes between
start and completion, orphan collection, concurrent readers, deletion of one
of several references and replay without double logging.

## Rollout order

Rough single-engineer estimates in working days, including compatibility
tests. Re-estimate after P0. Each phase can stop if its measured gain is small.

| Phase | Items | Days | Dependency |
|---|---|---:|---|
| 0 | Baseline and parity fixtures | 1–2 | Current performance work merged |
| 1 | P1-1 search expansion | 1–2 | P0 |
| 2 | P1-2 bounded outputs | 3–5 | P0 and reference contract |
| 3 | P1-3 context retrieval | 4–7 | Session-scoped store |
| 4 | P2-1 native batching | 2–4 | Bounded daemon replies |
| 5 | P1-4 and P1-5 sessions and search | 7–12 | Migration and recovery fixtures |
| 6 | P2-2 history accounting | 5–10 | Incremental session state and TS comparison |
| 7 | P2-3 execution journal | 3–5 | Shared storage and retention rules |

Profile P2-4 separately when bulk workloads warrant it.

## Not doing now

| Candidate | Reason to defer | Revisit when |
|---|---|---|
| Full agent rewrite | Keep the AI SDK, provider integrations, model loop, prompts, tool schemas, MCP, browser automation, UI and streaming in TS. Model inference dominates many turns. | Node remains a measured bottleneck after the data-intensive work moves |
| Native bindings, binary transport or Unix sockets | Keep the existing process isolation and HTTP interface | Profiling still shows meaningful transport overhead with bounded replies |
| Replacing logging or resource monitoring again | The preceding plan already addressed these paths | New measurements show a regression |

## Evidence

### Method

Run a release daemon and built agent on the same hardware and fixtures.
Record SHAs, versions, workload seed, warmup, cache state and concurrency.
Separate cold and warm runs. Collect enough operations per trial to report
p50 and p95. Track mock-provider turn time, time between calls, event-loop
delay, CPU, peak RSS per process and combined, V8 heap and GC pauses,
filesystem bytes written, request counts and bytes across the daemon boundary.
Include small workloads and interactive searches during background indexing.

| Workload | Cases | Primary signal |
|---|---|---|
| Session save | 10, 100, 500, 2,000 messages | Append time and bytes written vs history length |
| Conversation search | 100, 1,000, 10,000 chats | p95 for hits, misses and pinned scopes |
| Tool results | 10 KB, 100 KB, 1 MB, 10 MB | Wire bytes, memory and preview latency |
| Context grep | 100 MB and 1 GB stores | Literal and regex latency, cancellation |
| Request preparation | 32K, 128K, 256K token histories | Time per unchanged step and per edit |
| Batching | 4, 8, 16 calls | Wall time and unrelated search p95 |
| Concurrent agents | 1, 4, 8 agents | Throughput, tail latency and combined memory |
| Expanded search | 100 representative queries | Request count, latency and result parity |

### Prior evidence and hypotheses

The preceding plan reported large-repo grep p50 falling from 2,128 to
996 ms, small-repo grep from 122 to 54 ms, rare or absent reference lookups
from 1.02–1.10 s to 30–40 ms and logging caller cost from 58–73 to
0.34–0.43 µs. These figures describe earlier work. Rebaseline after merge.

The initial review suggested testing for 10–100× faster large-history
operations, 3–15× faster oversized output handling, 3–20× faster context
scans, 3–10× faster long-history preparation and 2–10× faster write-heavy
journaling. These speculative ranges have no measured agent baseline.
Use the observed results to decide what ships.

For example, a hypothetical eight-second turn with five seconds of inference
and three seconds of local work would take six seconds if local work became
three times faster. That saves 25% overall. Report both numbers for each
replay so a local improvement is easy to interpret.

### Results on the stacked branch

[Raw trials and scale matrix](benchmarks/agent-rewrite/local.json) compare
the same build with the old and new paths. The release daemon uses synthetic
data and deterministic embeddings. Values are medians of five timed trials
after warm-up, rounded to milliseconds. These are local operations. They do
not include model generation, network latency to providers or production data.

| Operation | Original path | New path | What the replay measures |
|---|---:|---:|---|
| 100 expanded searches | 306 ms | 123 ms | Same release index, three parallel chunk fetches vs one response |
| 100 groups of eight outlines | 364 ms | 68 ms | Parallel HTTP vs grouped calls, same results |
| Large file reply | 58,075 B | 3,795 B | Serialized JSON sizes, original verified after publication |
| Literal miss in 10 MB | 90 ms | 6 ms | One file with 100,001 lines |
| Read the last line by number | 90 ms | 4 ms | Same file, late page |
| Tail one line | 126 ms | 5 ms | Same file, last line retained |
| Append to a 500-message chat | 24 ms | 11 ms | Approximately 2 MB of history |
| Search miss in that chat | 9 ms | 1 ms | JSON restore vs trigram search |
| 25 history selections | 41 ms | 9 ms | After fingerprinting, with a shared 256-message prefix |
| Read 1,000 evaluation files | 168 ms | 26 ms | Parsing included, no remote judge |

The initial debug tail implementation converted every discarded line to JSON
and regressed. The retained implementation reuses byte buffers and serializes
only surviving lines. The separate mock search transport replay first reduced
400 calls to 100 per 100 searches. The live comparison above supersedes its
timing estimate.

In 20-operation scale trials the SQLite search miss at 10,000 chats took
3.6 ms p50 and 4.2 ms p95. A literal miss across 40 files totaling 1 GB took
523 ms p50 and 586 ms p95. The matrix also covers append lengths through 2,000
messages, local tool results to 10 MB and synthetic request preparation at
32K, 128K and 256K with up to eight concurrent callers. Process counters in
the matrix cover Node only. Real provider turns and cross-platform memory
measurements remain open.

### Post-merge comparison

The [recorded trials](benchmarks/agent-rewrite/post-merge.json) compare
master `553120cf` with migration `0e9e5d58` on the same two-CPU Linux host.
Both use their own release daemon and agent. The only files copied into
the master checkout were the two replay harness files. The tool catalog
and legacy parity checks match master. The unchanged Go registry and the 66 legacy
comparisons passed locally.

Run `python3 scripts/perf/agent.py --journal --load /tmp/results.json`
with the fixture described under [timeout and journal integration](#timeout-and-journal-integration).
The two paired rounds reversed execution order. Each cell shows master →
migration in milliseconds, using medians of ten trial statistics per build
(five trials of 20 operations per round after warm-up). All retained
indexing samples confirmed active indexing. A third round and its retry
failed the workload check on master before a pair completed. Neither
contributed timings.

| Indexing | Calls | Lookup p50 | Lookup p95 | Concurrent search p95 |
|---|---:|---:|---:|---:|
| No | 4 | 10.11 → 9.08 | 16.18 → 16.27 | 4.74 → 8.87 |
| No | 8 | 12.13 → 8.98 | 18.80 → 22.29 | 4.47 → 8.17 |
| No | 16 | 17.06 → 12.20 | 30.48 → 26.06 | 5.47 → 8.47 |
| Yes | 4 | 11.09 → 7.49 | 18.61 → 12.67 | 4.46 → 5.19 |
| Yes | 8 | 15.84 → 7.52 | 26.21 → 16.35 | 6.04 → 7.05 |
| Yes | 16 | 16.02 → 10.60 | 24.43 → 26.58 | 4.29 → 8.92 |

The migration used one tool request for four or eight calls and two for
sixteen. Median group latency improved at every size. Concurrent search
p95 increased in all six cases. At 16 calls during indexing it rose from
4.29 to 8.92 ms. Lookup p95 also rose in three cases. The timed search
includes synchronous dispatch of the lookup group. Keep model batching
opt-in, retain the eight-call limit and investigate contention with
independently timed clients before considering a wider rollout.

The separate direct replay on the migration daemon compared legacy and
native client paths. Medians of five trials per 100 operations were
634 → 512 ms for expanded search and 573 → 120 ms for groups of eight
outlines. The large-file response shrank from 58,075 to 3,795 bytes with
exact recovery. These measurements exclude model latency.

### Timeout and journal integration

At review, master was still at d31d1ada and the parent had advanced to
661aac60. Its new code prepares symbol lookups during indexing. The original
replay used d5d7ea12. The [follow-up](performance-handoff.md) includes c1e5f0e9.
The current comparison uses master after the nested-root changes.

The original replay called the daemon client directly. In the model's
`batch` tool, separate timeout signals prevented grouping. The client now
groups eligible calls by batch identity while retaining each deadline.
The tool remains opt-in through
`tool_batch` or `CODEBERG_TOOL_BATCH`. The following [Linux trials](benchmarks/agent-rewrite/load.json) use the
tool wrappers with default timeouts. The baseline is c4e600c0 with the
replay harness added. The timeout fix is d222967b. Each row gives
medians across five trials of 20 operations after one warmup trial. Each operation starts one unrelated
search and a group of distinct file outlines. Sixteen calls use two clients
running eight each. Durations are milliseconds.

| Indexing | Calls | Tool requests per group | Lookup p50 | Lookup p95 | Search p95 |
|---|---:|---:|---:|---:|---:|
| No | 4 | 4 → 1 | 8.00 → 2.38 | 14.53 → 3.96 | 13.10 → 4.12 |
| No | 8 | 8 → 1 | 8.70 → 1.41 | 19.95 → 3.00 | 15.45 → 3.23 |
| No | 16 | 16 → 2 | 9.23 → 1.91 | 18.05 → 3.31 | 12.28 → 2.90 |
| Yes | 4 | 4 → 1 | 3.96 → 1.60 | 7.73 → 2.84 | 6.39 → 2.84 |
| Yes | 8 | 8 → 1 | 4.40 → 1.43 | 7.84 → 3.73 | 5.70 → 3.60 |
| Yes | 16 | 16 → 2 | 6.46 → 1.98 | 14.22 → 2.57 | 11.89 → 2.59 |

Run `python3 scripts/perf/agent.py --load /tmp/load.json` with the release
daemon. The fixture uses 16 indexed files, deterministic embeddings with
2 ms simulated cost per text and 500 new files of ten functions each for
the indexing phase. All 60 timed health samples per loaded run reported
indexing. Idle and loaded runs use separate Node processes on the same
daemon. Compare versions within a row since cache state and host load vary.

Without a web journal, the highest sampled combined RSS during indexing
fell from 241 to 154 MiB. The longest observed Node GC event fell from
17.6 to 8.2 ms. RSS sums the Vitest process and daemon at operation
boundaries, excludes the synthetic embedder and may count shared pages
twice. GC observations are sparse and asynchronous. Both figures describe
these runs only.

#### Web journal

Adding `--journal` includes durable starts and completions in one temporary
run journal. At d222967b, the first append began syncing immediately, so
the first tool ran separately. At 1cc6ce14, a microtask collects synchronous
appends before the first write. Every tool still waits for its start to
sync and its outcome is durable before the result returns.

| Indexing | Calls | Tool requests per group | Lookup p50 | Lookup p95 | Search p95 |
|---|---:|---:|---:|---:|---:|
| No | 4 | 2 → 1 | 8.60 → 6.20 | 14.04 → 8.12 | 4.11 → 4.23 |
| No | 8 | 2 → 1 | 7.25 → 6.28 | 14.91 → 9.01 | 4.10 → 3.87 |
| No | 16 | 3 → 2 | 7.54 → 7.31 | 11.56 → 10.41 | 3.13 → 4.65 |
| Yes | 4 | 2 → 1 | 8.55 → 5.43 | 13.08 → 7.99 | 4.49 → 4.54 |
| Yes | 8 | 2 → 1 | 7.72 → 3.57 | 16.12 → 5.77 | 3.92 → 2.09 |
| Yes | 16 | 3 → 2 | 7.69 → 5.64 | 12.54 → 10.13 | 3.21 → 2.36 |

Lookup p95 fell in all six cases. Unrelated search latency varied. In
particular, idle search p95 rose by 1.52 ms with two concurrent batches.
The post-merge comparison revisits this case at the same concurrency.
The replay does not measure provider time, stream writes or agent startup.

### Scope and compatibility

- Search and lookup batching are capability-based. The batch endpoint admits
  only read-only snapshot lookups, with eight calls per group. The agent
  retains orchestration, evidence, journaling, cancellation and output budgets.
- The local worker uses private pipes and a root chosen by the agent. Context
  ordering, JS-specific regex, extra skill roots and exceptional long-line
  cases retain their compatibility paths. Tools requiring raw results or
  unsupported evidence extraction still use inline transport.
- SQLite replaces the backend write path only in converted or explicitly
  enabled stores. The browser still sends a full history. The agent hashes
  messages and sends changed payloads. Numeric estimates and prefix digests
  drive Rust history selection. The SDK owns provider formatting, retry and
  summarization. Durable journal output deduplication is run-local because
  deleting a chat and cleaning shared context have different lifetimes.
- Learning acceleration covers the measured bulk file reads. TS keeps the
  scoring, export rules and remote judges. No whole-runtime rewrite is needed.
