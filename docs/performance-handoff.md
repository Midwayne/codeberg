# Performance work remaining

[Performance plan](performance-plan.md) · [Agent rewrite plan](agent-rewrite-plan.md) · [Worker runbook](../backend/docs/agent-worker.md)

## Branch order and release checks

- **Keep [PR #50](https://github.com/Midwayne/codeberg/pull/50) open.**
  The original `trace_path` schema failure is fixed at `68634f07`. Watcher
  coverage and indexing starvation fixes followed at `95318f3b` and
  `c1e5f0e9`. The CI run for that revision was cancelled during a dependency
  clone when the branch advanced.
- **Resolve the new schema differences before merging PR #50.**
  The nested-root change at `5de8575d` updated the `repo` descriptions for
  `hybrid_search`, `find_references` and `grep`. The pinned Go registry
  still has the old descriptions. The isolated migration commit
  `b5b82c5e` updates those three fixture strings during CI. It leaves
  production behavior, schema types and equality checks unchanged. Bring
  that commit or an equivalent fix into the perf PR and confirm all five
  jobs on the exact head. Check the [parent run](https://github.com/Midwayne/codeberg/actions/runs/51884115501).
- **Review the migration separately.** The migration branch incorporated
  `c1e5f0e9` at `82bcfba5` and `5de8575d` at `9ac1f558`. Compare it against
  `perf/plan-improvements` until the parent lands. Master was `d31d1ada`
  when the comparison ran. Neither branch was merged into master.
- **After the parent lands**, record the actual master SHA, check for any
  additional changes, and repeat the same-host comparisons in the
  [agent plan](agent-rewrite-plan.md#timeout-and-journal-integration).
  This is agent P0-1. If the parent is squashed, check the migration diff
  carefully so it does not reintroduce parent changes.

## Latest combined checks

- With the nested-root change and the fixture update at `b5b82c5e`,
  `make check build` passed 120 Rust tests. The macOS CoreML test was
  skipped on Linux. The Go registry parity suite passed. The pinned
  Go/C comparison passed 22 checks in each of i8, f32 and vector-off
  modes. Local comparison used the fixture worker and USearch. Remote
  provider validation belongs to the GitHub job.
- Graph, project routing, stalled-worker recovery, both release replays and
  the journaled load replay passed. With a 750 ms fallback interval and
  continuous edits, a temporary project dropped a moved dotted directory
  after 0.20 s and discovered an edit made outside the watched tree via
  a hard link after 1.01 s.
- The launcher and `make agent-check` passed on the combined branch before
  the nested-root update (2,191 passed, 21 skipped). The worker-enabled
  selection passed 69 tests with two skipped. The web build warned about
  large chunks. The subsequent parent change affected Rust and documentation.
- Offline copy now resolves the destination parent before creating a new
  directory. A test verifies that a symlink back into the source is rejected
  without writing anything. All store checks used disposable fixtures.

## Perf branch

| Area | Work left and evidence to collect |
|---|---|
| Memory and idle CPU | Investigate the large project's 2.3–2.6 GiB RSS after the full scenario sequence, previously about 2.0 GiB. Distinguish retained live graphs and lookups from allocator retention. Measure idle CPU after the deferred snapshot write completes. |
| P1-22, web UI | Timed polls pause in hidden tabs. Measure visible-tab requests and CPU before deciding which high-frequency polls justify server push. |
| P2-8, ONNX | Run the supported runtime and a real model on target hardware. Compare thread counts, batch sizes, tokenization overlap and buffer reuse against cold indexing time, peak memory and query latency. The synthetic embedder cannot answer this. |
| P3-2, pgvector | Bulk writes are in place. Measure concurrency on one connection versus a bounded pool, including update contention and connection limits. |
| P3-3, remote filters | Design payload fields, backfill and compatibility for existing remote indexes. Verify repo, kind and path filters against exact results before replacing the current oversampling and ID fallback. |
| P4-1, selective local search | Build a recall benchmark using exact filtered nearest neighbors. Compare brute force and wider approximate searches across filter selectivities before choosing a threshold. |

P1-14 deliberately retains content verification on restart. Trusting timestamps
and sizes alone misses offline edits. Keep the rejected optimizations in the
original plan closed unless new profiling changes the evidence.

## Migration branch

- **Storage rollout covers perf P1-23.** The Rust worker supports transactional
  deltas, indexed search and paging. JSON remains the default for existing
  stores. The browser still sends the full chat to the agent. Decide whether
  to change defaults only after a backup and restore rehearsal using disposable
  copies, including edits, deletes, concurrent writers and a downgrade export.
  Stop writers for conversion. Interrupted copies require a fresh destination.
  Resuming in place, preventing old clients from writing to an obsolete copy,
  and automatic cutover are outside the current converter.
- **Recovery and retention.** Exercise disk exhaustion, interrupted writes,
  backup restoration and compaction on supported platforms. Check for orphaned
  tool payloads after interruption. Journal deduplication is scoped to a run.
  Deleting the run removes its payloads. There is no shared garbage collector
  across chats, context and journals.
- **Representative measurements.** Repeat with concurrent real provider turns
  on target Linux and macOS machines. Include startup, streaming, filesystem
  writes, peak memory across all processes and GC. The local replays exclude
  provider latency and sample only selected processes.
- **Compatibility boundaries.** The native lookup batch accepts four read-only
  tools and up to eight calls. Model batching remains opt-in. Raw consumers
  and tools requiring unsupported evidence stay inline. JS-specific regex,
  extra skill roots and exceptional lines retain TypeScript paths. Keep these
  paths until parity and measurements justify expanding coverage.

## Validation before merge

At `82bcfba5`, the combined build passed `make check build` with 118 Rust tests. One macOS
CoreML test requires a native runtime and was ignored on Linux. The live
release replay verified expanded search parity, grouped results and exact
large-file recovery. Median time for 100 expanded searches fell from 433 to
158 ms. For 100 direct groups of eight lookups it fell from 486 to 105 ms.
The 58,075-byte file response used 3,795 bytes on the wire with local spill.

### Journaled load comparison

[Recorded trials](benchmarks/agent-rewrite/stacked.json) compare the actual
parent (`c1e5f0e9`) and migration (`82bcfba5`) builds, before the nested-root change.
Run `python3 scripts/perf/agent.py --journal --load /tmp/run.json` in each checkout after building its own release daemon.
For the parent, copy just the migration's `scripts/perf/agent.py` and
`agent/src/core/tools/replay-load.test.ts` into a disposable checkout.
The control uses the migration build with only `agent/src/web/runs/journal.ts`
from `d222967b` to isolate scheduling. Each of the three versions ran first,
second and third once. Every cell below is the median of 15 trial statistics
in milliseconds, with 20 operations per trial and one warm-up trial per size
in each round. Each operation starts the model lookups and then issues a
concurrent search. Sixteen lookups use two clients with eight calls each.

| Indexing | Calls | Lookup p50, parent → migration | Lookup p95, parent → migration | Search p95, parent → migration |
|---|---:|---:|---:|---:|
| No | 4 | 9.00 → 4.79 | 15.95 → 8.46 | 3.92 → 4.14 |
| No | 8 | 10.15 → 4.78 | 20.45 → 9.35 | 3.21 → 3.48 |
| No | 16 | 16.75 → 7.14 | 25.87 → 16.33 | 4.63 → 5.66 |
| Yes | 4 | 8.12 → 4.97 | 13.48 → 9.53 | 3.75 → 4.34 |
| Yes | 8 | 9.12 → 4.77 | 13.31 → 11.79 | 3.09 → 4.50 |
| Yes | 16 | 17.71 → 6.03 | 31.43 → 11.71 | 4.14 → 3.58 |

All 4, 8 and 16 call groups used 1, 1 and 2 HTTP tool requests respectively.
The parent used 4, 8 and 16. All sampled busy checks confirmed active indexing.
Lookup latency improved in every case. Concurrent search p95 was higher in
five of six cases, with the largest increase at eight calls while indexing.
Keep the current limit and measure concurrent search separately during rollout.

### Scheduling experiment

The shorter trials suggested a tail-latency regression for unrelated searches.
A second idle run used 100 operations per trial with two simultaneous groups
of eight. It also recorded `submittedMs` from just before the search API call,
excluding the synchronous setup of the lookup groups. Each variant again ran
15 trials with rotating order. No competing build ran during the replay.

| Journal start | Lookup p50 | Lookup p95 | Concurrent search p95 | Search p95 from submission |
|---|---:|---:|---:|---:|
| Immediate write, d222967b | 8.80 | 18.11 | 5.04 | 4.60 |
| Current microtask | 8.00 | 14.45 | 4.90 | 4.66 |
| Experimental next event loop turn | 6.87 | 12.34 | 4.42 | 4.35 |

The longer comparison did not reproduce the earlier search slowdown against
the immediate-write control. Delaying the write with `setImmediate` improved
the overall median, but one of three rounds regressed on both metrics.
The 0.47 ms search gain is smaller than the variation between rounds.
Keep the existing microtask until larger runs show a repeatable improvement,
including streaming and loaded indexing. This experiment does not resolve
the difference against the full perf branch above.
